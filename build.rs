use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

fn embed(root: &Path, dir: &Path, code: &mut String, hash: &mut DefaultHasher) {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    for path in files {
        if path.is_dir() {
            embed(root, &path, code, hash);
        } else {
            let name = path.strip_prefix(root).unwrap().to_str().unwrap();
            name.hash(hash);
            fs::read(&path).unwrap().hash(hash);
            let absolute = path.canonicalize().unwrap();
            code.push_str(&format!("({name:?}, include_bytes!({absolute:?})),\n"));
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=image-builder");
    println!("cargo:rerun-if-changed=boards");
    let mut paths: Vec<_> = fs::read_dir("boards")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| path.join("board.toml"))
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    let mut boards = String::from("const BOARD_DEFINITIONS: &[&str] = &[\n");
    let out = Path::new(&env::var_os("OUT_DIR").unwrap()).to_path_buf();
    assert!(!paths.is_empty(), "no board definitions");
    let mut setting_names = std::collections::BTreeSet::new();
    let mut manifest = String::from("load_board_settings() {\ncase \"$1\" in\n");
    for path in paths {
        let source = fs::read_to_string(&path).unwrap();
        let definition: toml::Table = toml::from_str(&source).unwrap();
        let id = definition["id"].as_str().unwrap();
        assert!(
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        );
        assert_eq!(
            path.parent().unwrap().file_name().unwrap().to_str(),
            Some(id)
        );
        manifest.push_str(&format!("{id})\n"));
        let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
        let image = definition["image"]
            .as_str()
            .unwrap()
            .strip_suffix(".zst")
            .unwrap();
        manifest.push_str(&format!("board_image={}\n", quote(image)));
        let settings = definition["build"].as_table().unwrap();
        for (key, value) in settings {
            assert!(
                key.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            );
            setting_names.insert(key.clone());
            manifest.push_str(&format!("board_{key}={}\n", quote(value.as_str().unwrap())));
        }
        manifest.push_str(";;\n");
        boards.push_str(&format!(
            "include_str!({:?}),\n",
            path.canonicalize().unwrap()
        ));
    }
    manifest.push_str("*) printf 'Unsupported board: %s\\n' \"$1\" >&2; return 1 ;;\nesac\n}\n");
    let reset = setting_names
        .iter()
        .map(|name| format!("unset board_{name}\n"))
        .collect::<String>();
    manifest = manifest.replacen("case", &format!("{reset}case"), 1);
    fs::write(out.join("board-settings.sh"), &manifest).unwrap();
    boards.push_str("];\n");
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("boards.rs"),
        boards,
    )
    .unwrap();
    let mut hash = DefaultHasher::new();
    let mut code = String::from("const FILES: &[(&str, &[u8])] = &[\n");
    embed(
        Path::new("image-builder"),
        Path::new("image-builder"),
        &mut code,
        &mut hash,
    );
    embed(Path::new("."), Path::new("./boards"), &mut code, &mut hash);
    for name in ["Cargo.toml", "Cargo.lock", "build.rs"] {
        println!("cargo:rerun-if-changed={name}");
        let path = Path::new(name).canonicalize().unwrap();
        fs::read(&path).unwrap().hash(&mut hash);
        code.push_str(&format!(
            "(\"rust-project/{name}\", include_bytes!({path:?})),\n"
        ));
    }
    println!("cargo:rerun-if-changed=src");
    let mut project = String::new();
    embed(Path::new("."), Path::new("./src"), &mut project, &mut hash);
    for line in project.lines() {
        code.push_str(&line.replacen("(\"src/", "(\"rust-project/src/", 1));
        code.push('\n');
    }
    manifest.hash(&mut hash);
    code.push_str("(\"board-settings.sh\", include_bytes!(concat!(env!(\"OUT_DIR\"), \"/board-settings.sh\"))),\n");
    code.push_str(&format!(
        "];\nconst BUNDLE: &str = \"{:016x}\";\n",
        hash.finish()
    ));
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("bundle.rs"),
        code,
    )
    .unwrap();
}
