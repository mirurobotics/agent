// internal crates
use crate::http::{errors::HTTPErr, path, query::QueryParams, request, ClientI};
use backend_api::models::GitCommit;

// ================================ FREE FUNCTIONS ================================= //
pub async fn get(
    client: &impl ClientI,
    id: &str,
    expansions: &[&str],
    token: &str,
) -> Result<GitCommit, HTTPErr> {
    let query = QueryParams::new().expand(expansions);
    let url = path::url(client.base_url(), &["git_commits", id])?;
    let request = request::Params::get(&url)
        .with_query(query)
        .with_token(token);
    super::client::fetch(client, request).await
}
