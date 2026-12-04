use app_lib::{fsops, searchmod, vault};
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!("qw_{}_{}_{}", tag, std::process::id(), n));
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn crud_and_history() {
    let base = tmp("crud");
    let internal = base.join(".quarkwiki");
    let rel = "wiki-tech/notes/redis.md";

    // 新建：写 frontmatter 骨架
    fsops::create_doc(&base, rel, "Redis 主从", "note").unwrap();
    assert!(base.join(rel).exists());
    let d = fsops::read_doc(&base, rel).unwrap();
    assert!(d.content.contains("title: Redis 主从"));

    // 第一次保存：旧骨架进历史
    let r1 = fsops::save_doc(&base, &internal, rel, "v2 content").unwrap();
    assert_eq!(std::fs::read_to_string(base.join(rel)).unwrap(), "v2 content");
    assert!(r1.history.is_some(), "首次改内容应产出旧版本历史");

    // 第二次保存：再产出历史
    let r2 = fsops::save_doc(&base, &internal, rel, "v3 content").unwrap();
    assert!(r2.history.is_some());

    // 删除：软删除，原路径消失、回收站非空
    fsops::delete_doc(&base, &internal, rel).unwrap();
    assert!(!base.join(rel).exists());
    let trash = internal.join("trash");
    assert!(trash.exists());

    std::fs::remove_dir_all(&base).ok();
}

#[test]
fn path_safety() {
    let base = tmp("safe");
    assert!(fsops::safe_join(&base, "../etc/passwd").is_err());
    assert!(fsops::safe_join(&base, "C:/Windows").is_err());
    assert!(fsops::safe_join(&base, "a/b.md").is_ok());
    std::fs::remove_dir_all(&base).ok();
}

#[test]
fn tree_and_search() {
    let base = tmp("tree");
    std::fs::create_dir_all(base.join("wiki-tech/notes")).unwrap();
    std::fs::write(base.join("wiki-tech/notes/a.md"), "# A\n关于 Redis 缓存\n").unwrap();
    std::fs::write(base.join("wiki-tech/notes/b.md"), "# B\n无关内容\n").unwrap();
    // 点目录应被跳过
    std::fs::create_dir_all(base.join(".quarkwiki")).unwrap();

    let vaults = vec!["wiki-tech".to_string()];
    let tree = vault::build_tree(&base, &vaults);
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].name, "wiki-tech");

    let hits = searchmod::search(&base, "Redis");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].path.ends_with("a.md"));
    assert!(hits[0].snippet.contains("Redis"));

    std::fs::remove_dir_all(&base).ok();
}
