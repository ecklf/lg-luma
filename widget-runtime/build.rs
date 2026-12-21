fn main() {
    let path = "../assets/ui-icons";
    println!("cargo:rerun-if-changed={path}");
    let mut names = std::fs::read_dir(path)
        .unwrap()
        .filter_map(|entry| {
            let name = entry.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".svg").map(str::to_owned)
        })
        .collect::<Vec<_>>();
    names.sort();
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(output.join("icons.rs"), format!("&{names:?}")).unwrap();
}
