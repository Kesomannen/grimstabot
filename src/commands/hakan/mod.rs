use crate::commands::Router;

mod recipe;
mod role;
mod stock;
mod wr;

pub fn commands() -> Router {
    Router::new()
}
