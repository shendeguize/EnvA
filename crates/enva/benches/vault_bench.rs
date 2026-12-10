//! Criterion benchmarks for `VaultStore` read/write hot paths.
//!
//! Run with:
//! ```text
//! cargo bench -p enva --bench vault_bench
//! ```
//! `vault_load_default_kdf` is skipped unless `ENVA_BENCH_DEFAULT_KDF=1`,
//! because Argon2id with the production parameters dominates wall-clock time.
//! Every other benchmark uses a deliberately cheap KDF.

use std::collections::HashSet;
use std::hint::black_box;
use std::path::Path;

use criterion::{criterion_group, criterion_main, Criterion};
use enva::vault::{KdfParams, VaultStore};

const PASSWORD: &str = "bench-password";
const SECRET_COUNT: usize = 1000;
const APP_COUNT: usize = 100;
const SECRETS_PER_APP: usize = 10;
const MERGE_SECRET_COUNT: usize = 50;

fn fast_kdf() -> KdfParams {
    KdfParams {
        algorithm: "argon2id".into(),
        memory_cost: 8192,
        time_cost: 1,
        parallelism: 1,
    }
}

fn default_kdf() -> KdfParams {
    KdfParams::default()
}

fn alias(index: usize) -> String {
    format!("secret-{index:04}")
}

fn app_name(index: usize) -> String {
    format!("app-{index:03}")
}

/// Builds a vault with `SECRET_COUNT` secrets and `APP_COUNT` apps. Each app
/// binds `SECRETS_PER_APP` secrets; `app-bulk` binds all of them.
fn build_large_vault(dir: &Path) -> (String, String) {
    let path = dir.join("large.vault.json");
    let path_string = path.to_str().unwrap().to_string();
    let mut store = VaultStore::create(&path_string, PASSWORD, Some(fast_kdf())).unwrap();
    for index in 0..SECRET_COUNT {
        store
            .set(
                &alias(index),
                &format!("KEY_{index:04}"),
                &format!("value-{index:04}"),
                "bench secret",
                &["bench".to_string()],
            )
            .unwrap();
    }
    for app_index in 0..APP_COUNT {
        let name = app_name(app_index);
        store
            .create_app(&name, "bench app", "/usr/bin/bench")
            .unwrap();
        for offset in 0..SECRETS_PER_APP {
            let secret_index = (app_index * SECRETS_PER_APP + offset) % SECRET_COUNT;
            let override_key = (offset % 2 == 0).then(|| format!("OVERRIDE_{offset}"));
            store
                .assign(&name, &alias(secret_index), override_key.as_deref())
                .unwrap();
        }
    }
    store.create_app("app-bulk", "bulk app", "").unwrap();
    for index in 0..SECRET_COUNT {
        store.assign("app-bulk", &alias(index), None).unwrap();
    }
    store.save().unwrap();
    (path_string, PASSWORD.to_string())
}

/// Builds two small, overlapping-by-nothing vaults for the merge benchmark.
fn build_merge_pair(dir: &Path) -> (Vec<u8>, VaultStore) {
    let local_path = dir.join("merge-local.vault.json");
    let local_string = local_path.to_str().unwrap().to_string();
    let mut local = VaultStore::create(&local_string, PASSWORD, Some(fast_kdf())).unwrap();
    for index in 0..MERGE_SECRET_COUNT {
        local
            .set(
                &alias(index),
                &format!("LOCAL_KEY_{index}"),
                "local-value",
                "",
                &[],
            )
            .unwrap();
    }
    local.save().unwrap();
    let local_bytes = local.export_bytes().unwrap();

    let remote_path = dir.join("merge-remote.vault.json");
    let remote_string = remote_path.to_str().unwrap().to_string();
    let mut remote = VaultStore::create(&remote_string, PASSWORD, Some(fast_kdf())).unwrap();
    for index in 0..MERGE_SECRET_COUNT {
        remote
            .set(
                &alias(index + MERGE_SECRET_COUNT),
                &format!("REMOTE_KEY_{index}"),
                "remote-value",
                "",
                &[],
            )
            .unwrap();
    }
    remote.save().unwrap();
    (local_bytes, remote)
}

fn bench_load_fast_kdf(c: &mut Criterion, path: &str) {
    c.bench_function("vault_load_fast_kdf", |b| {
        b.iter(|| black_box(VaultStore::load(black_box(path), black_box(PASSWORD)).unwrap()))
    });
}

fn bench_load_default_kdf(c: &mut Criterion, dir: &Path) {
    if std::env::var_os("ENVA_BENCH_DEFAULT_KDF").is_none() {
        eprintln!(
            "skipping vault_load_default_kdf (set ENVA_BENCH_DEFAULT_KDF=1 to enable; \
             production Argon2id is intentionally expensive)"
        );
        return;
    }
    let path = dir.join("default-kdf.vault.json");
    let path_string = path.to_str().unwrap().to_string();
    {
        let mut store = VaultStore::create(&path_string, PASSWORD, Some(default_kdf())).unwrap();
        store.set("bench", "BENCH_KEY", "value", "", &[]).unwrap();
        store.save().unwrap();
    }
    c.bench_function("vault_load_default_kdf", |b| {
        b.iter(|| {
            black_box(VaultStore::load(black_box(&path_string), black_box(PASSWORD)).unwrap())
        })
    });
}

fn bench_read_paths(c: &mut Criterion, store: &VaultStore) {
    c.bench_function("vault_list_all_1000", |b| {
        b.iter(|| black_box(store.list(black_box(None)).unwrap()))
    });
    c.bench_function("vault_list_app_1000", |b| {
        b.iter(|| black_box(store.list(black_box(Some("app-000"))).unwrap()))
    });
    c.bench_function("vault_get_app_secret_bindings_1000", |b| {
        b.iter(|| {
            black_box(
                store
                    .get_app_secret_bindings(black_box("app-bulk"))
                    .unwrap(),
            )
        })
    });
    c.bench_function("vault_list_all_metadata_100_apps", |b| {
        b.iter(|| black_box(store.list_all_metadata().unwrap()))
    });
    c.bench_function("vault_clone_selected_small", |b| {
        let mut aliases = HashSet::new();
        for index in 0..10 {
            aliases.insert(alias(index));
        }
        let apps = HashSet::from([String::from("app-000")]);
        b.iter(|| {
            black_box(
                store
                    .clone_selected(black_box(&aliases), black_box(&apps), true)
                    .unwrap(),
            )
        })
    });
}

fn bench_export_bytes(c: &mut Criterion, path: &str) {
    let mut store = VaultStore::load(path, PASSWORD).unwrap();
    c.bench_function("vault_export_bytes_1000", |b| {
        b.iter(|| black_box(store.export_bytes().unwrap()))
    });
}

fn bench_merge_small(c: &mut Criterion, local_bytes: &[u8], remote: &VaultStore) {
    c.bench_function("vault_merge_small_50_plus_50", |b| {
        b.iter(|| {
            let mut local = VaultStore::load_from_bytes(black_box(local_bytes), PASSWORD).unwrap();
            local
                .merge_from(black_box(remote), &[], None, None)
                .unwrap();
            black_box(local.export_bytes().unwrap())
        })
    });
}

fn vault_benches(c: &mut Criterion) {
    let dir = tempfile::tempdir().unwrap();
    let (path, _password) = build_large_vault(dir.path());
    let store = VaultStore::load(&path, PASSWORD).unwrap();
    let (merge_local_bytes, merge_remote) = build_merge_pair(dir.path());

    bench_load_fast_kdf(c, &path);
    bench_load_default_kdf(c, dir.path());
    bench_read_paths(c, &store);
    bench_export_bytes(c, &path);
    bench_merge_small(c, &merge_local_bytes, &merge_remote);
}

criterion_group!(benches, vault_benches);
criterion_main!(benches);
