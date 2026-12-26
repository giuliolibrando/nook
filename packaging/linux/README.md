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
   gpg --armor --export "Nook packages" > packaging/linux/nook.asc
   ```

3. In **Settings → Environments**, make the environment `linux-repositories` and allow only the branch `main`
   to use it. Save the key as a secret of that environment, not of the whole repository, so that no other
   workflow can read it:

   ```bash
   gh secret set LINUX_REPOSITORY_KEY --env linux-repositories < nook-packages-secret.asc
   ```

   Move the file out of the repository. Commit `packaging/linux/nook.asc`, the public key: the packages carry it.
4. Set the repository variable `LINUX_REPOSITORIES` to `true`.

Each release fills the repositories by itself, except for pre-releases. To fill them from a release
that is already there, run the workflow by hand with its tag. It takes only packages that `release.yml` made and attested, which
it does since the version after 0.7.0, and none that is older than what is published.

## Packages that add the repository

Once the repositories are on, the `.deb` and the `.rpm` of a stable release add them to the system when they are
installed, with their key. A user downloads Nook once, and then has the new versions with `apt upgrade` or
`dnf upgrade`:

```bash
sudo apt install ./Nook_*_amd64.deb
sudo dnf install ./Nook-*.x86_64.rpm
```

The package does it only once: a repository that the user removed or turned off stays so. It goes away with the
package. To keep it out from the start, before installing:

```bash
echo NOOK_ADD_REPOSITORY=no | sudo tee -a /etc/default/nook
```

The scripts are in `repository/`. Packages built in another way do not have them.

## Arch User Repository

`aur.yml` publishes each stable release as `nook-remote-bin` (`nook-bin` is another program there), so that
`yay -S nook-remote-bin` installs it. To set it up:

1. Make an account on <https://aur.archlinux.org>, and a key only for this:

   ```bash
   ssh-keygen -t ed25519 -N "" -C "Nook on the AUR" -f nook-aur
   ```

2. Put the contents of `nook-aur.pub` in **My Account → SSH Public Key**.
3. Save the contents of `nook-aur` as the repository secret `AUR_SSH_KEY`, and delete both files.
4. Set the repository variable `AUR` to `true`.

The first release after that makes the package. To publish one that is already there, run the workflow by hand.
Like the repositories, it takes only a package that `release.yml` made and attested.

## Adding a repository by hand

These work from version 0.7.0.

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
sudo pacman -Sy nook-remote-bin
```
