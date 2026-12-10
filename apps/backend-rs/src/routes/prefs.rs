use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as PgJson;
use sqlx::FromRow;

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util::ValidJson;

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(get_prefs).patch(patch_prefs))
}

const DEFAULT_MONEY: &str = "#30d158";
const DEFAULT_HOLIDAY: &str = "#6b7280";

#[derive(Debug, FromRow)]
struct PrefsRow {
    kanban_lists: PgJson<Vec<String>>,
    show_moneyapp_events: bool,
    moneyapp_color: Option<String>,
    show_holidays: bool,
    holiday_color: Option<String>,
    ics_export_token: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PrefsOut {
    kanban_lists: Vec<String>,
    show_money_app_events: bool,
    money_app_color: String,
    show_holidays: bool,
    holiday_color: String,
    ics_export_token: Option<String>,
}

impl PrefsOut {
    fn from_row(row: Option<PrefsRow>) -> Self {
        match row {
            Some(r) => Self {
                kanban_lists: r.kanban_lists.0,
                show_money_app_events: r.show_moneyapp_events,
                money_app_color: r.moneyapp_color.unwrap_or_else(|| DEFAULT_MONEY.into()),
                show_holidays: r.show_holidays,
                holiday_color: r.holiday_color.unwrap_or_else(|| DEFAULT_HOLIDAY.into()),
                ics_export_token: r.ics_export_token,
            },
            None => Self {
                kanban_lists: vec![],
                show_money_app_events: true,
                money_app_color: DEFAULT_MONEY.into(),
                show_holidays: true,
                holiday_color: DEFAULT_HOLIDAY.into(),
                ics_export_token: None,
            },
        }
    }
}

const COLUMNS: &str = "kanban_lists, show_moneyapp_events, moneyapp_color, show_holidays, holiday_color, \
                       ics_export_token";

async fn get_prefs(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<PrefsOut>> {
    let owner = user.owner_id();
    let mut row = sqlx::query_as::<_, PrefsRow>(&format!("SELECT {COLUMNS} FROM user_prefs WHERE user_id = $1"))
        .bind(&owner)
        .fetch_optional(&st.db)
        .await?;

    if row.as_ref().is_some_and(|r| r.ics_export_token.is_none()) {
        row = sqlx::query_as::<_, PrefsRow>(&format!(
            "UPDATE user_prefs SET ics_export_token = $2 WHERE user_id = $1 RETURNING {COLUMNS}"
        ))
        .bind(&owner)
        .bind(uuid::Uuid::new_v4().to_string())
        .fetch_optional(&st.db)
        .await?;
    }
    Ok(Json(PrefsOut::from_row(row)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdatePrefs {
    kanban_lists: Option<Vec<String>>,
    show_money_app_events: Option<bool>,
    money_app_color: Option<String>,
    show_holidays: Option<bool>,
    holiday_color: Option<String>,
}

async fn patch_prefs(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(p): ValidJson<UpdatePrefs>,
) -> ApiResult<Json<PrefsOut>> {
    if let Some(lists) = &p.kanban_lists {
        if lists.len() > 100 || lists.iter().any(|s| s.chars().count() > 50) {
            return Err(ApiError::bad_request("kanbanLists inválido"));
        }
    }

    // Só as colunas enviadas entram no DO UPDATE; as demais ficam como estão.
    let mut updates = vec!["updated_at = now()"];
    if p.kanban_lists.is_some() {
        updates.push("kanban_lists = EXCLUDED.kanban_lists");
    }
    if p.show_money_app_events.is_some() {
        updates.push("show_moneyapp_events = EXCLUDED.show_moneyapp_events");
    }
    if p.money_app_color.is_some() {
        updates.push("moneyapp_color = EXCLUDED.moneyapp_color");
    }
    if p.show_holidays.is_some() {
        updates.push("show_holidays = EXCLUDED.show_holidays");
    }
    if p.holiday_color.is_some() {
        updates.push("holiday_color = EXCLUDED.holiday_color");
    }

    let sql = format!(
        "INSERT INTO user_prefs (user_id, kanban_lists, show_moneyapp_events, moneyapp_color, show_holidays, \
                                 holiday_color) \
         VALUES ($1,$2,$3,$4,$5,$6) \
         ON CONFLICT (user_id) DO UPDATE SET {} \
         RETURNING {COLUMNS}",
        updates.join(", ")
    );

    let row = sqlx::query_as::<_, PrefsRow>(&sql)
        .bind(user.owner_id())
        .bind(PgJson(p.kanban_lists.unwrap_or_default()))
        .bind(p.show_money_app_events.unwrap_or(true))
        .bind(p.money_app_color.unwrap_or_else(|| DEFAULT_MONEY.into()))
        .bind(p.show_holidays.unwrap_or(true))
        .bind(p.holiday_color.unwrap_or_else(|| DEFAULT_HOLIDAY.into()))
        .fetch_one(&st.db)
        .await?;

    Ok(Json(PrefsOut::from_row(Some(row))))
}
