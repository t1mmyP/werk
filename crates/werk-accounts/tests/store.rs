use std::path::Path;

use werk_accounts::{Account, ProjectSettings, Provider, Store};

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

    // Deleting an account unassigns it from projects.
    store.delete_account(&work.id).unwrap();
    assert_eq!(store.accounts().unwrap().len(), 1);
    assert_eq!(store.project(repo).unwrap().account_id, None);
}
