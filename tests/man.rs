//! The manual pages in `man/man1/` are generated from botd-mem's command
//! definition, so they cannot drift from what botd-mem parses.
//!
//! Run with `BOTD_MEM_BLESS=1` to write them again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use botd_mem::cli::Cli;
use clap::{Command, CommandFactory};
use clap_mangen::Man;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("man/man1")
}

#[test]
fn manual_pages_match_the_command() {
    let pages = pages();
    let folder = folder();
    if std::env::var_os("BOTD_MEM_BLESS").is_some() {
        std::fs::create_dir_all(&folder).expect("make man/man1");
        for entry in std::fs::read_dir(&folder).expect("read man/man1") {
            std::fs::remove_file(entry.expect("list man/man1").path()).expect("remove a page");
        }
        for (name, page) in &pages {
            std::fs::write(folder.join(name), page).expect("write a page");
        }
        return;
    }
    let mut on_disk = BTreeMap::new();
    for entry in std::fs::read_dir(&folder).expect("read man/man1") {
        let path = entry.expect("list man/man1").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        on_disk.insert(name, std::fs::read_to_string(&path).expect("read a page"));
    }
    let stale: Vec<_> = pages
        .keys()
        .chain(on_disk.keys())
        .filter(|name| pages.get(*name) != on_disk.get(*name))
        .collect();
    assert!(
        stale.is_empty(),
        "man/man1 differs from the command in {stale:?}; run `BOTD_MEM_BLESS=1 cargo test --test man`"
    );
}

#[test]
fn every_command_has_a_page() {
    let pages = pages();
    assert!(pages.contains_key("botd-mem.1"));
    assert!(pages["botd-mem-serve.1"].contains(".BR botd\\-mem (1)"));
    assert!(pages.contains_key("botd-mem-service-install.1"));
    assert!(!pages.contains_key("botd-mem-help.1"));
}

/// Every argument says what it is, so no page lists a bare name.
#[test]
fn every_argument_has_help() {
    let mut root = Cli::command();
    root.build();
    let mut bare = Vec::new();
    undocumented(&root, &mut bare);
    assert!(
        bare.is_empty(),
        "these arguments have no doc comment: {bare:?}"
    );
}

fn undocumented(command: &Command, bare: &mut Vec<String>) {
    let name = command.get_display_name().unwrap_or(command.get_name());
    for arg in command.get_arguments().filter(|arg| !arg.is_hide_set()) {
        if arg.get_help().is_none() && arg.get_long_help().is_none() {
            bare.push(format!("{name} {}", arg.get_id()));
        }
    }
    for sub in command.get_subcommands() {
        undocumented(sub, bare);
    }
}

/// Each page by its file name.
fn pages() -> BTreeMap<String, String> {
    let mut root = Cli::command().disable_help_subcommand(true);
    root.build();
    let mut pages = BTreeMap::new();
    pages.insert("botd-mem.1".to_owned(), page(&root, &["botd"]));
    subpages(&root, &mut pages);
    pages
}

/// The pages of a command's subcommands, each linking back to it.
fn subpages(command: &Command, pages: &mut BTreeMap<String, String>) {
    let parent = command.get_display_name().unwrap_or(command.get_name());
    for sub in command.get_subcommands().filter(|sub| !sub.is_hide_set()) {
        let name = sub.get_display_name().unwrap_or(sub.get_name());
        pages.insert(format!("{name}.1"), page(sub, &[parent]));
        subpages(sub, pages);
    }
}

/// One page, with no date and no version, so a release changes no page.
fn page(command: &Command, see_also: &[&str]) -> String {
    let name = command.get_display_name().unwrap_or(command.get_name());
    let man = Man::new(command.clone());
    let mut sections = Vec::new();
    man.render_name_section(&mut sections).unwrap();
    man.render_synopsis_section(&mut sections).unwrap();
    man.render_description_section(&mut sections).unwrap();
    if command.get_arguments().any(|arg| !arg.is_hide_set()) {
        man.render_options_section(&mut sections).unwrap();
    }
    if command.get_subcommands().any(|sub| !sub.is_hide_set()) {
        man.render_subcommands_section(&mut sections).unwrap();
    }
    // Each section clap renders starts with roff's two-line preamble. The
    // page needs it once, before the title.
    let sections = String::from_utf8(sections).unwrap();
    let preamble: Vec<&str> = sections.lines().take(2).collect();
    let mut page = format!(
        "{}\n.TH {name} 1 \"\" botd-mem \"botd-mem manual\"\n",
        preamble.join("\n")
    );
    for line in sections.lines().filter(|line| !preamble.contains(line)) {
        page.push_str(line);
        page.push('\n');
    }
    page.push_str(".SH \"SEE ALSO\"\n");
    let links: Vec<String> = see_also
        .iter()
        .map(|other| format!(".BR {} (1)", other.replace('-', "\\-")))
        .collect();
    page.push_str(&links.join(",\n"));
    page.push_str("\n.PP\nFor usage and configuration, see https://github.com/odonckers/memd.\n");
    page
}
