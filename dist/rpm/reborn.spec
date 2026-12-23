Name:           reborn
Version:        0.1.2
Release:        1%{?dist}
Summary:        Brings your Linux session back after any crash, power cut or forced shutdown
License:        GPL-3.0-or-later
URL:            https://github.com/pro1gramer-hic/reborn
Source0:        %{url}/archive/refs/tags/v%{version}/%{name}-%{version}.tar.gz
# The crates of Cargo.lock, made with: cargo vendor --locked --versioned-dirs
Source1:        %{name}-%{version}-vendor.tar.gz

BuildRequires:  cargo >= 1.85
BuildRequires:  rust >= 1.85
BuildRequires:  systemd-rpm-macros

%global extension reborn@pro1gramer-hic.github.io

%description
reborn saves your desktop session continuously and, after a crash, a power cut or a
forced shutdown, starts your applications again and puts their windows back on the
right screen and workspace. It works on X11, GNOME, KDE Plasma, Sway, Hyprland and
other wlroots compositors.

%prep
%autosetup -a 1
mkdir -p .cargo
cat > .cargo/config.toml << 'CARGO'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
CARGO

%build
cargo build --release --frozen --offline

%install
install -Dm755 target/release/reborn %{buildroot}%{_bindir}/reborn
install -Dm644 dist/systemd/reborn.service %{buildroot}%{_userunitdir}/reborn.service
install -Dm644 dist/autostart/reborn.desktop %{buildroot}%{_sysconfdir}/xdg/autostart/reborn.desktop
install -Dm644 -t %{buildroot}%{_datadir}/gnome-shell/extensions/%{extension} extension/%{extension}/*
install -Dm644 dist/completions/reborn.bash %{buildroot}%{_datadir}/bash-completion/completions/reborn
install -Dm644 dist/completions/_reborn %{buildroot}%{_datadir}/zsh/site-functions/_reborn
install -Dm644 dist/completions/reborn.fish %{buildroot}%{_datadir}/fish/vendor_completions.d/reborn.fish

%post
if command -v systemctl >/dev/null 2>&1; then
    systemctl --global enable reborn.service
fi
if [ "$1" -eq 1 ]; then
    reborn banner
    echo "reborn starts with your next session. GNOME: log out and back in, then run"
    echo "  gnome-extensions enable %{extension}"
fi

%preun
if [ "$1" -eq 0 ] && command -v systemctl >/dev/null 2>&1; then
    systemctl --global disable reborn.service
fi

%files
%license LICENSE
%doc README.md docs/adapters.md
%{_bindir}/reborn
%{_userunitdir}/reborn.service
%config(noreplace) %{_sysconfdir}/xdg/autostart/reborn.desktop
%{_datadir}/gnome-shell/extensions/%{extension}/
%{_datadir}/bash-completion/completions/reborn
%{_datadir}/zsh/site-functions/_reborn
%{_datadir}/fish/vendor_completions.d/reborn.fish

%changelog
* Wed Dec 23 2026 pro1gramer-hic <229914866+pro1gramer-hic@users.noreply.github.com> - 0.1.2-1
- A desktop entry that cannot be read no longer stops every save: it is
  skipped. Thanks to jordanwinner.
- reborn update offers the newer version that APT or DNF know, and reborn
  update --on asks by itself when the machine starts.
- MATE Terminal and QTerminal come back in the folders of their shells.
  Thanks to foundhack and jordanwinner.
- On X11, panels and the desktop are no longer saved as applications. Thanks
  to foundhack.
- Control characters in saved names and folders are shown as text. Thanks to
  vashisht-k.

* Tue Dec 22 2026 pro1gramer-hic <229914866+pro1gramer-hic@users.noreply.github.com> - 0.1.1-1
- GNOME Shell extension on GNOME 51
- Restored applications run at normal priority
- Apostrophes quoted in the dry-run preview, by vashisht-k

* Sat Dec 19 2026 pro1gramer-hic <229914866+pro1gramer-hic@users.noreply.github.com> - 0.1.0-1
- Terminals in their folders, editors and browsers found by title
- Packages for Debian, Ubuntu, Fedora and Arch Linux
- Security audit: no command line saved, peers and state files checked, never as root

* Thu Dec 17 2026 pro1gramer-hic <229914866+pro1gramer-hic@users.noreply.github.com> - 0.0.1-1
- First package
