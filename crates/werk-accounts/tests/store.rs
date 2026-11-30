use std::path::Path;

use werk_accounts::{Account, ProjectSettings, Provider, Store};

#[test]
fn project_flags_are_optional_and_persist() {
    // projects.json written before favorites/archiving existed still loads.
    let old: ProjectSettings = serde_json::from_str(r#"{"accountId":"a1","displayName":"Game"}"#).unwrap();
    assert!(!old.favorite && !old.archived);
    // Unset flags are not written out.
    let json = serde_json::to_string(&old).unwrap();
    assert!(!json.contains("favorite") && !json.contains("archived"));

    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let repo = Path::new("D:/Projects/Pinned");
    store.save_project(repo, &ProjectSettings { favorite: true, archived: true, ..Default::default() }).unwrap();
    let loaded = store.project(repo).unwrap();
    assert!(loaded.favorite && loaded.archived);
    // Clearing both drops the entry again.
    store.save_project(repo, &ProjectSettings::default()).unwrap();
    assert_eq!(store.project(repo).unwrap(), ProjectSettings::default());
}

fn account(label: &str, host: &str) -> Account {
    Account {
        id: String::new(),
        label: label.into(),
        provider: Provider::GitHub,
        host: host.into(),
        username: "tim".into(),
        author_name: "Tim".into(),
        author_email: "tim@example.com".into(),
        ssh_key_path: Some("  ".into()),
        has_token: false,
    }
}

#[test]
fn accounts_and_projects_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    assert!(store.accounts().unwrap().is_empty());

    // Host gets normalised, blank SSH key becomes None, id is generated.
    let private = store.save_account(account("GitHub privat", " https://GitHub.com/ "), None).unwrap();
    let work = store.save_account(account("GitLab Firma", "gitlab.firma.de"), None).unwrap();
    assert_eq!(private.host, "github.com");
    assert_eq!(private.ssh_key_path, None);
    assert!(!private.id.is_empty() && private.id != work.id);

    let matches = store
        .matching_accounts(&["git@gitlab.firma.de:team/game.git".to_string()])
        .unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].label, "GitLab Firma");

    let repo = Path::new("D:/Projects/MyGame");
    let settings = ProjectSettings { account_id: Some(work.id.clone()), ..Default::default() };
    store.save_project(repo, &settings).unwrap();
    assert_eq!(store.project(repo).unwrap(), settings);
    // Trailing slashes (and on Windows, case) do not create a second entry.
    assert_eq!(store.project(Path::new("D:/Projects/MyGame/")).unwrap(), settings);

    // Verbatim Windows prefix maps to the same entry.
    if cfg!(windows) {
        assert_eq!(store.project(Path::new(r"\\?\D:\Projects\MyGame")).unwrap(), settings);
    }

    // Deleting an account unassigns it from projects.
    store.delete_account(&work.id).unwrap();
    assert_eq!(store.accounts().unwrap().len(), 1);
    assert_eq!(store.project(repo).unwrap().account_id, None);
}

#[test]
fn guesses_the_account_of_a_repository() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mk = |label: &str, user: &str, email: &str| {
        let mut a = account(label, "github.com");
        a.username = user.into();
        a.author_email = email.into();
        store.save_account(a, None).unwrap()
    };
    let private = mk("privat", "tim", "tim@home.de");
    let work = mk("firma", "tim-work", "tim@firma.de");
    let gitlab = store.save_account(account("gitlab", "gitlab.com"), None).unwrap();
    let guess = |urls: &[&str], email: Option<&str>, default: Option<&str>, fallback: Option<&str>| {
        let urls: Vec<String> = urls.iter().map(|s| s.to_string()).collect();
        store.guess_account(&urls, email, default, fallback).unwrap().map(|a| a.label)
    };

    // Repository owner beats everything else.
    assert_eq!(guess(&["git@github.com:Tim-Work/game.git"], Some("tim@home.de"), Some(&private.id), None).as_deref(), Some("firma"));
    // Then the commit email.
    assert_eq!(guess(&["https://github.com/studio/game.git"], Some("tim@firma.de"), Some(&private.id), None).as_deref(), Some("firma"));
    // Then the default account, if it is on the remote's host.
    assert_eq!(guess(&["https://github.com/studio/game.git"], None, Some(&work.id), None).as_deref(), Some("firma"));
    assert_eq!(guess(&["https://github.com/studio/game.git"], None, Some(&gitlab.id), None), None);
    // A single account on the host is enough.
    assert_eq!(guess(&["https://gitlab.com/studio/game.git"], None, None, None).as_deref(), Some("gitlab"));
    // No account on the host -> none.
    assert_eq!(guess(&["https://bitbucket.org/studio/game.git"], Some("tim@home.de"), Some(&private.id), None), None);
    // Local repositories: email, else the fallback.
    assert_eq!(guess(&[], Some("TIM@home.de"), None, Some(&work.id)).as_deref(), Some("privat"));
    assert_eq!(guess(&[], None, Some(&private.id), Some(&work.id)).as_deref(), Some("firma"));
    assert_eq!(guess(&[], None, Some(&private.id), None), None);
}
