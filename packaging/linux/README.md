# Linux packages

A release has a `.deb`, an `.rpm`, an `.AppImage` and an Arch package (`.pkg.tar.zst`). The workflow
`linux-repositories.yml` then puts the first two and the last in signed repositories for apt, dnf
and pacman, on GitHub Pages, so that they are updated with the rest of the system. It only runs
once it is set up:

1. In **Settings → Pages**, choose **GitHub Actions** as the source.
2. Make a key for signing, without a passphrase, and keep a copy of it in a safe place. Users have to
   trust another key by hand if it is lost.

   ```bash
   gpg --batch --passphrase "" --quick-generate-key "Nook packages" rsa4096 sign never
   gpg --armor --export-secret-keys "Nook packages" > nook-packages-secret.asc
   ```

3. Save the contents of that file as the repository secret `LINUX_REPOSITORY_KEY`.
4. Set the repository variable `LINUX_REPOSITORIES` to `true`.

Each release fills the repositories by itself, except for pre-releases. To fill them from a release
that is already there, run the workflow by hand with its tag. Releases before the first one with an `.rpm`
cannot be used.

## Adding a repository

These work once the repositories are published. Then add them to the installation section of the main README.

Debian and Ubuntu:

```bash
sudo curl -fsSLo /etc/apt/keyrings/nook.asc https://giuliolibrando.github.io/nook/nook.asc
sudo curl -fsSLo /etc/apt/sources.list.d/nook.sources https://giuliolibrando.github.io/nook/nook.sources
sudo apt update && sudo apt install nook
```

Fedora:

```bash
sudo curl -fsSLo /etc/yum.repos.d/nook.repo https://giuliolibrando.github.io/nook/nook.repo
sudo dnf install nook
```

Arch:

```bash
curl -fsSLO https://giuliolibrando.github.io/nook/nook.asc
sudo pacman-key --add nook.asc
sudo pacman-key --lsign-key "$(gpg --show-keys --with-colons nook.asc | awk -F: '$1 == "fpr" { print $10; exit }')"
printf '\n[nook]\nServer = https://giuliolibrando.github.io/nook/arch/$arch\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Sy nook-bin
```
