#[path = "src/embed_migrations.rs"]
mod migrations;

fn main() {
    migrations::embed_migrations();
}
