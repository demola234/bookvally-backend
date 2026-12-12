//! Ownership rules for DELETE /v1/catalog/books/{id}.
//!
//! Runs against a throwaway database created by `sqlx::test` (needs
//! DATABASE_URL pointing at a Postgres server, e.g. the one from `just up`).

use feat_catalog::adapters::repository::PgCatalogRepository;
use feat_catalog::application::ports::CatalogRepository;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(pool: &PgPool, handle: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (id, handle) VALUES (gen_random_uuid(), $1) RETURNING id")
        .bind(handle)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn book(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO books (id, title) VALUES (gen_random_uuid(), 'Dune') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn file(pool: &PgPool, user_id: Uuid, book_id: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO book_files (id, user_id, book_id, source, file_name, format, storage_key)
         VALUES (gen_random_uuid(), $1, $2, 'device', 'dune.epub', 'epub', 'books/' || $1 || '/dune.epub')
         RETURNING id",
    )
    .bind(user_id)
    .bind(book_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn count(pool: &PgPool, sql: &str, id: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

const BOOKS: &str = "SELECT count(*) FROM books WHERE id = $1";
const FILES_FOR_BOOK: &str = "SELECT count(*) FROM book_files WHERE book_id = $1";

#[sqlx::test(migrations = "../../../migrations")]
async fn non_owner_cannot_delete_someone_elses_book(pool: PgPool) {
    let owner = user(&pool, "owner").await;
    let attacker = user(&pool, "attacker").await;
    let b = book(&pool).await;
    file(&pool, owner, b).await;

    let repo = PgCatalogRepository::new(pool.clone());
    let result = repo.remove_user_copy(b, attacker).await.unwrap();

    assert!(result.is_none(), "caller with no copy must get not-found");
    assert_eq!(count(&pool, BOOKS, b).await, 1, "book must survive");
    assert_eq!(
        count(&pool, FILES_FOR_BOOK, b).await,
        1,
        "owner's file must survive"
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn shared_book_keeps_other_users_copy(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    let bob = user(&pool, "bob").await;
    let b = book(&pool).await;
    file(&pool, alice, b).await;
    file(&pool, bob, b).await;

    let repo = PgCatalogRepository::new(pool.clone());
    let keys = repo.remove_user_copy(b, alice).await.unwrap().unwrap();

    assert_eq!(keys, vec![format!("books/{alice}/dune.epub")]);
    assert_eq!(count(&pool, BOOKS, b).await, 1, "bob still has it");
    assert_eq!(count(&pool, FILES_FOR_BOOK, b).await, 1);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn last_copy_removes_the_book(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    let b = book(&pool).await;
    file(&pool, alice, b).await;

    let repo = PgCatalogRepository::new(pool.clone());
    assert!(repo.remove_user_copy(b, alice).await.unwrap().is_some());

    assert_eq!(count(&pool, BOOKS, b).await, 0);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn book_on_someone_elses_shelf_is_kept(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    let bob = user(&pool, "bob").await;
    let b = book(&pool).await;
    file(&pool, alice, b).await;
    sqlx::query(
        "INSERT INTO library_items (id, user_id, book_id) VALUES (gen_random_uuid(), $1, $2)",
    )
    .bind(bob)
    .bind(b)
    .execute(&pool)
    .await
    .unwrap();

    let repo = PgCatalogRepository::new(pool.clone());
    assert!(repo.remove_user_copy(b, alice).await.unwrap().is_some());

    assert_eq!(
        count(&pool, BOOKS, b).await,
        1,
        "bob's shelf still points at it"
    );
    assert_eq!(count(&pool, FILES_FOR_BOOK, b).await, 0);
}
