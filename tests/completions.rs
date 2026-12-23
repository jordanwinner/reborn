use std::fs;
use std::process::Command;

fn file(path: &str) -> String {
    fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).expect(path)
}

/// The words before the description, for each line of a section of `reborn --help`.
fn section(name: &str) -> Vec<Vec<String>> {
    let out = Command::new(env!("CARGO_BIN_EXE_reborn"))
        .arg("--help")
        .output()
        .expect("reborn runs");
    let help = String::from_utf8(out.stdout).expect("UTF-8");
    let lines: Vec<Vec<String>> = help
        .lines()
        .skip_while(|line| *line != name)
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter(|line| !line.starts_with("   "))
        .map(|line| {
            let line = line.trim();
            let words = line.split_once("  ").map_or(line, |(words, _)| words);
            words
                .split_whitespace()
                .map(|word| word.trim_matches(['[', ']', ',', '|']).to_owned())
                .filter(|word| !word.is_empty())
                .collect()
        })
        .collect();
    assert!(!lines.is_empty(), "{name} is in the help");
    lines
}

/// The commands, the options of the commands, and the options of reborn itself.
fn help() -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut commands, mut arguments) = (Vec::new(), Vec::new());
    for mut words in section("Commands:") {
        arguments.extend(words.split_off(1));
        commands.append(&mut words);
    }
    (commands, arguments, section("Options:").concat())
}

fn sorted(mut words: Vec<String>) -> Vec<String> {
    words.sort();
    words
}

#[test]
fn bash_completes_every_command_and_option() {
    let script = file("dist/completions/reborn.bash");
    let offered = script
        .split("compgen -W '")
        .skip(1)
        .filter_map(|rest| rest.split_once('\''))
        .flat_map(|(words, _)| words.split_whitespace().map(str::to_owned))
        .collect();
    let (commands, arguments, options) = help();
    assert_eq!(
        sorted(offered),
        sorted([commands, arguments, options].concat())
    );
}

#[test]
fn zsh_completes_every_command_and_option() {
    let script = file("dist/completions/_reborn");
    assert!(script.starts_with("#compdef reborn\n"));
    let offered = script
        .lines()
        .filter_map(|line| line.trim().strip_prefix('\'')?.split_once(':'))
        .map(|(command, _)| command.to_owned())
        .filter(|command| command.chars().all(char::is_alphanumeric))
        .collect();
    let (commands, arguments, options) = help();
    assert_eq!(sorted(offered), sorted(commands));
    for option in [arguments, options].concat() {
        assert!(
            script
                .split(|c: char| c != '-' && !c.is_alphanumeric())
                .any(|word| word == option),
            "{option} is completed"
        );
    }
}

#[test]
fn fish_completes_every_command_and_option() {
    let script = file("dist/completions/reborn.fish");
    let after = |flag: &str| -> Vec<String> {
        let words: Vec<&str> = script.split_whitespace().collect();
        words
            .windows(2)
            .filter(|pair| pair[0] == flag)
            .map(|pair| pair[1].to_owned())
            .collect()
    };
    let (commands, arguments, options) = help();
    assert_eq!(sorted(after("-a")), sorted(commands));
    let long = after("-l").into_iter().map(|name| format!("--{name}"));
    let short = after("-s").into_iter().map(|name| format!("-{name}"));
    assert_eq!(
        sorted(long.chain(short).collect()),
        sorted([arguments, options].concat())
    );
}

#[test]
fn every_package_installs_the_completions() {
    let bash = "/usr/share/bash-completion/completions/reborn";
    let fish = "/usr/share/fish/vendor_completions.d/reborn.fish";
    let zsh = "/usr/share/zsh/site-functions/_reborn";
    let debian_zsh = "/usr/share/zsh/vendor-completions/_reborn";
    let manifest = file("Cargo.toml");
    let (deb, rpm) = manifest
        .split_once("[package.metadata.generate-rpm]")
        .expect("both packages");
    for path in [bash, fish, debian_zsh] {
        assert!(deb.contains(&path[1..]), "the .deb installs {path}");
    }
    let spec = file("dist/rpm/reborn.spec").replace("%{_datadir}", "/usr/share");
    let (_, listed) = spec.split_once("%files").expect("a list of files");
    for path in [bash, fish, zsh] {
        assert!(rpm.contains(path), "the .rpm installs {path}");
        assert!(
            spec.contains(&format!("%{{buildroot}}{path}")),
            "the spec installs {path}"
        );
        assert!(
            listed.lines().any(|line| line == path),
            "the spec lists {path}"
        );
        for pkgbuild in ["dist/aur/reborn/PKGBUILD", "dist/aur/reborn-bin/PKGBUILD"] {
            assert!(
                file(pkgbuild).contains(&format!("\"$pkgdir{path}\"")),
                "{pkgbuild} installs {path}"
            );
        }
    }
}
