use uuid::Uuid;

pub struct BookSearchResult {
    pub id: Uuid,
    pub title: String,
    pub author: Option<String>,
    pub cover_url: Option<String>,
    pub genre: Option<String>,
    pub published_year: Option<i16>,
}
