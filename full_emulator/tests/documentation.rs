// Keep the implementation ledger and source comments searchable together.
use std::{collections::BTreeSet, fs, path::Path};

fn scan(path: &Path, ids: &mut BTreeSet<String>) {
    if path.is_dir() {
        for child in fs::read_dir(path).unwrap() {
            let p = child.unwrap().path();
            if p.is_dir() || p.extension().is_some_and(|v| v == "rs" || v == "swift") {
                scan(&p, ids)
            }
        }
        return;
    }
    for line in fs::read_to_string(path).unwrap().lines() {
        for s in line.split('[').skip(1) {
            let Some((tag, _)) = s.split_once(']') else {
                continue;
            };
            let Some((kind, id)) = tag.split_once(' ') else {
                continue;
            };
            if matches!(
                kind,
                "ASSUMPTION" | "MODEL" | "RESTRICTION" | "OMISSION" | "UNIMPLEMENTED" | "OBSERVER"
            ) {
                assert!(id.contains('-') && !id.contains(' '), "Bad ID {tag}");
                ids.insert(tag.to_owned());
            }
        }
    }
}
#[test]
fn all_implementation_tags_have_documentation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut docs = BTreeSet::new();
    scan(&root.join("docs/restrictions.md"), &mut docs);
    let mut source = BTreeSet::new();
    scan(&root.join("packages"), &mut source);
    scan(&root.join("full_emulator/src"), &mut source);
    scan(&root.join("full_emulator/examples"), &mut source);
    scan(&root.join("full_emulator/macos"), &mut source);
    assert!(!source.is_empty());
    assert_eq!(source, docs)
}
