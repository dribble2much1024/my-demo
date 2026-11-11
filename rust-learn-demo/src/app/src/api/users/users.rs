use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
struct User {
    id: u64,
    name: String,
}

#[derive(Debug, Deserialize)]
struct CreateUser {
    name: String,
}

#[derive(Debug, Deserialize)]
struct UpdateUser {
    name: String,
}

pub fn users_router() -> Router<AppState> {
    // 不用 nest("/users", ...)：nest 会把内层 "/" 只映射到 `/users`，
    // `/users/` 没有注册路由会落到 fallback 404。这里显式注册完整路径，
    // 并同时覆盖带尾斜杠的集合路径。
    Router::<AppState>::new()
        .route("/users", get(list_users).post(create_user))
        .route("/users/", get(list_users).post(create_user))
        // 当前登录用户：身份来自 OAuth Session，数据来自本地 users 表。
        .route("/users/me", get(current_user))
        .route(
            "/users/{id}",
            get(get_user).put(update_user).delete(delete_user),
        )
}

// GET /users —— 读取本地用户表。
async fn list_users(State(state): State<AppState>) -> Result<Json<Vec<User>>, StatusCode> {
    let users = sqlx::query_as::<_, User>("SELECT id, name FROM users ORDER BY id")
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(users))
}

// POST /users
async fn create_user(
    State(state): State<AppState>,
    Json(payload): Json<CreateUser>,
) -> Result<(StatusCode, Json<User>), StatusCode> {
    let result = sqlx::query("INSERT INTO users (name) VALUES (?)")
        .bind(&payload.name)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((
        StatusCode::CREATED,
        Json(User {
            id: result.last_insert_rowid() as u64,
            name: payload.name,
        }),
    ))
}

// GET /users/me
//
// 登录时 `SqliteUserDirectory` 已经把 Provider sub upsert 成本地用户，
// 并把本地用户 ID 写进 Session。这里只需按 Session 里的 ID 读取数据库，
// 不需要再信任任何浏览器传入的用户标识。
async fn current_user(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<User>, StatusCode> {
    let session =
        oauth2_oidc::flow::require_session(&state.oauth, &headers, oauth2_oidc::util::now_unix())
            .map_err(|_| StatusCode::UNAUTHORIZED)?;

    let user = sqlx::query_as::<_, User>("SELECT id, name FROM users WHERE id = ?")
        .bind(session.local_user_id as i64)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    user.map(Json).ok_or(StatusCode::NOT_FOUND)
}

// GET /users/{id}
async fn get_user(
    Path(id): Path<u64>,
    State(state): State<AppState>,
) -> Result<Json<User>, StatusCode> {
    let user = sqlx::query_as::<_, User>("SELECT id, name FROM users WHERE id = ?")
        .bind(id as i64)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    user.map(Json).ok_or(StatusCode::NOT_FOUND)
}

// PUT /users/{id}
async fn update_user(
    Path(id): Path<u64>,
    State(state): State<AppState>,
    Json(payload): Json<UpdateUser>,
) -> Result<Json<User>, StatusCode> {
    let result = sqlx::query("UPDATE users SET name = ? WHERE id = ?")
        .bind(&payload.name)
        .bind(id as i64)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if result.rows_affected() == 0 {
        return Err(StatusCode::NOT_FOUND);
    }

    Ok(Json(User {
        id,
        name: payload.name,
    }))
}

// DELETE /users/{id}
async fn delete_user(Path(id): Path<u64>, State(state): State<AppState>) -> StatusCode {
    match sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id as i64)
        .execute(&state.db)
        .await
    {
        Ok(result) if result.rows_affected() > 0 => StatusCode::NO_CONTENT,
        Ok(_) => StatusCode::NOT_FOUND,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}
