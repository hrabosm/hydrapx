use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header::LOCATION},
    response::{AppendHeaders, IntoResponse},
};
use uuid::Uuid;
use validator::Validate;

use crate::{
    dtos::post::{CreatePost, UpdatePost},
    errors::AppError,
    models::post::Post,
    state::AppState,
};

fn validate_create_post(post: &CreatePost) -> Result<(), AppError> {
    if let Err(error) = post.validate() {
        return Err(AppError::Validation(error.to_string()));
    }
    Ok(())
}

fn validate_update_post(post: &UpdatePost) -> Result<(), AppError> {
    if let Err(error) = post.validate() {
        return Err(AppError::Validation(error.to_string()));
    }
    Ok(())
}

pub async fn get_posts(
    State(app_state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    let query = sqlx::query_as::<_, Post>(
        "SELECT id, author_id, media_key, caption, created_at, updated_at FROM posts;",
    );
    let posts = query
        .fetch_all(&app_state.pool)
        .await
        .map_err(AppError::Database)?;

    Ok(Json(posts))
}

pub async fn get_post(
    State(app_state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let query =
        sqlx::query_as::<_, Post>("SELECT id, author_id, media_key, caption, created_at, updated_at FROM posts WHERE id = $1;").bind(id);

    let post_result = query.fetch_optional(&app_state.pool).await;

    match post_result {
        Ok(Some(post)) => Ok(Json(post)),
        Ok(None) => Err(AppError::NotFound(String::from("Post"), id)),
        Err(error) => Err(AppError::Database(error)),
    }
}

pub async fn create_post(
    State(app_state): State<Arc<AppState>>,
    Json(payload): Json<CreatePost>,
) -> Result<impl IntoResponse, AppError> {
    validate_create_post(&payload)?;

    let query = sqlx::query_as::<_, Post>(
        "INSERT INTO posts (author_id, media_key, caption) VALUES ($1, $2, $3) RETURNING id, author_id, media_key, caption, created_at, updated_at;",
    )
    .bind(&payload.author_id)
    .bind(&payload.media_key)
    .bind(&payload.caption);

    let post = query
        .fetch_one(&app_state.pool)
        .await
        .map_err(AppError::Database)?;

    let location = format!("/posts/{}", post.id);
    let headers = AppendHeaders([(LOCATION, location)]);

    Ok((StatusCode::CREATED, headers, Json(post)))
}

pub async fn update_post(
    State(app_state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdatePost>,
) -> Result<impl IntoResponse, AppError> {
    validate_update_post(&payload)?;

    let query = sqlx::query_as::<_, Post>(
        "UPDATE posts SET caption = $1, updated_at = NOW() WHERE id = $2 RETURNING id, author_id, media_key, caption, created_at, updated_at;",
    )
    .bind(&payload.caption)
    .bind(&id);

    let post = query
        .fetch_optional(&app_state.pool)
        .await
        .map_err(AppError::Database)?;

    match post {
        Some(post) => Ok(Json(post)),
        None => Err(AppError::NotFound(String::from("Post"), id)),
    }
}

pub async fn delete_post(
    State(app_state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    let result = sqlx::query("DELETE FROM posts WHERE id = $1;")
        .bind(&id)
        .execute(&app_state.pool)
        .await;

    match result {
        Ok(result) => {
            if result.rows_affected() == 1 {
                Ok(StatusCode::NO_CONTENT)
            } else {
                Err(AppError::NotFound(String::from("Post"), id))
            }
        }
        Err(error) => Err(AppError::Database(error)),
    }
}
