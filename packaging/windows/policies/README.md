# Group Policy for Nook

With these templates an administrator decides some settings of Nook for all users of a Windows domain, or of one computer.
A setting that a policy decides is locked in Nook, with the note "Managed by your organization".

## Installing the templates

Each release has them in `Nook_policies.zip`.

- **Domain:** copy `nook.admx`, `en-US` and `it-IT` to `\\<domain>\SYSVOL\<domain>\Policies\PolicyDefinitions`.
- **One computer:** copy them to `C:\Windows\PolicyDefinitions`.

The policies are then under **Administrative Templates → Nook**, for the computer and for the user. Those of the computer win.
Restart Nook after a change: most rules hold at once, but a share with an AI assistant that is on ends at the next start.

## Policies

They are values of `Software\Policies\Nook`, in `HKEY_LOCAL_MACHINE` or `HKEY_CURRENT_USER`. A value that is not there leaves the choice to the user.

| Value | Type | Effect |
| --- | --- | --- |
| `AllowSharing` | `REG_DWORD` | `0`: no terminal can be shared |
| `AllowSharingWithPeople` | `REG_DWORD` | `0`: no links to watch a terminal in a browser |
| `AllowSharingWithAI` | `REG_DWORD` | `0`: AI assistants cannot reach Nook over MCP |
| `AllowSavingPasswords` | `REG_DWORD` | `0`: Nook saves and syncs no passwords |
| `AllowedVaults` | `REG_MULTI_SZ` | The only vaults where passwords can be saved |
| `AllowIgnoringCertificates` | `REG_DWORD` | `0`: the options that skip the certificate check of RDP, SPICE and WinRM have no effect. The certificate of an RDP server or of a site opened through a server can still be accepted, and the options of `ssh` do not change |
| `AllowSessionRecording` | `REG_DWORD` | `0`: sessions cannot be recorded |
| `AllowUpdateCheck` | `REG_DWORD` | `0`: Nook does not look for new versions |
| `SessionLogging` | `REG_DWORD` | `1`: every terminal session is logged; `0`: none is |
| `SessionLogDirectory` | `REG_EXPAND_SZ` | Folder of the logs, for example `\\server\logs\%USERNAME%` |
| `SessionLogRetentionDays` | `REG_DWORD` | Days after which logs are removed |

Vaults: `bitwarden`, `onepassword`, `kdbx_file`, `keepassxc`, `passbolt`, `proton_pass`, `encrypted_file`, `portable_encrypted_file`, `libsecret`.

## What they do not do

- Passwords saved before a policy came stay where they are, and can still be used and deleted.
- Nook writes the logs with the rights of the user, who can delete them unless the folder prevents it.
- They bind Nook, not the user: another program on the same computer follows its own rules.
