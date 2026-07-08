fn main() {
    let spec = app::routes::build_openapi_spec();
    let doc = serde_json::to_string_pretty(&spec).expect("serialize openapi");
    println!("{doc}");
}
