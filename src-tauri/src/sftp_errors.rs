//! What `sftp` says when the server refuses something, in plain words.

/// How the errors of the server start, before the path.
const REFUSALS: [&str; 8] = [
    "remote mkdir ",
    "remote rmdir ",
    "remote delete ",
    "remote open ",
    "remote rename ",
    "remote setstat ",
    "remote fsetstat ",
    "dest open ",
];

/// The error for the user. What is not known stays as `sftp` wrote it, and so does what comes
/// before the refusal, as the number of files that were copied.
pub(crate) fn plain_error(error: String) -> String {
    let Some((start, verb)) = REFUSALS
        .iter()
        .filter_map(|verb| Some((error.rfind(verb)?, *verb)))
        .max()
    else {
        return error;
    };
    let (before, refusal) = error.split_at(start);
    // Of a warning printed before it, nothing is needed.
    let before = if before.ends_with(" — ") {
        ""
    } else {
        before
    };
    match refusal
        .strip_prefix(verb)
        .and_then(|rest| rest.rsplit_once(": "))
        .and_then(|(path, reason)| told(verb, path, reason))
    {
        Some(told) => format!("{before}{told}"),
        None => error,
    }
}

fn told(verb: &str, path: &str, reason: &str) -> Option<String> {
    // `rename` names two paths: what is refused is the first, for all the user can tell.
    let path = path.split("\" to \"").next().unwrap_or(path);
    let path = path.trim_matches('"');
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let folder = if folder.is_empty() { "/" } else { folder };
    // A file is first written next to its place, under a name the user has never seen.
    let is_part = name.starts_with(".nook-");
    Some(match (reason, verb) {
        ("Permission denied", "remote mkdir " | "dest open ")
            if is_part || verb != "dest open " =>
        {
            format!("The server does not let you write in the folder \"{folder}\"")
        }
        ("Permission denied", _) => {
            format!("The server does not let you do this with \"{path}\": permission denied")
        }
        ("No such file or directory", "remote mkdir " | "dest open ") => {
            format!("There is no folder \"{folder}\" on the server")
        }
        ("No such file or directory", _) => format!("\"{path}\" is no longer on the server"),
        ("Failure", "remote mkdir ") => format!(
            "The server could not create the folder \"{path}\". There may already be something with that name"
        ),
        ("Failure", "remote rmdir ") => format!(
            "The server could not delete the folder \"{path}\". There may be something new in it"
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(error: &str) -> String {
        plain_error(error.to_string())
    }

    #[test]
    fn what_the_server_refuses_is_told_in_plain_words() {
        for (error, expected) in [
            (
                "remote mkdir \"/srv/x\": Permission denied",
                "The server does not let you write in the folder \"/srv\"",
            ),
            (
                "remote mkdir \"/srv/x\": Failure",
                "The server could not create the folder \"/srv/x\". There may already be something with that name",
            ),
            (
                "remote delete /srv/a b: Permission denied",
                "The server does not let you do this with \"/srv/a b\": permission denied",
            ),
            (
                "remote rename \"/a\" to \"/b\": Permission denied",
                "The server does not let you do this with \"/a\": permission denied",
            ),
            (
                "1 of 3 files copied. dest open \"/srv/.nook-0.part\": Permission denied",
                "1 of 3 files copied. The server does not let you write in the folder \"/srv\"",
            ),
            (
                "dest open \"/srv/a\": Permission denied",
                "The server does not let you do this with \"/srv/a\": permission denied",
            ),
            (
                "Warning: hello — remote open \"/x\": No such file or directory",
                "\"/x\" is no longer on the server",
            ),
        ] {
            assert_eq!(told(error), expected);
        }
    }

    #[test]
    fn other_errors_stay_as_they_are() {
        for error in [
            "Connection closed",
            "remote mkdir \"/x\": Quota exceeded",
            "remote open nothing",
        ] {
            assert_eq!(told(error), error);
        }
    }
}
