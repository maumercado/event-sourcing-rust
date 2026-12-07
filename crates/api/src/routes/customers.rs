//! Customer extension configuration endpoints.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use domain::{CustomerId, ExtensionConfig};
use event_store::EventStore;
use serde::Serialize;

use crate::error::ApiError;
use crate::routes::orders::AppState;

#[derive(Serialize)]
pub struct ExtensionConfigResponse {
    pub version: i64,
    pub config: ExtensionConfig,
}

/// PUT /customers/:id/extension-config — replace a customer's extension rules.
#[tracing::instrument(skip(state, config))]
pub async fn put_extension_config<S: EventStore + Clone + 'static>(
    State(state): State<Arc<AppState<S>>>,
    Path(id): Path<String>,
    Json(config): Json<ExtensionConfig>,
) -> Result<Json<ExtensionConfigResponse>, ApiError> {
    let version = state
        .order_service
        .configure_extensions(parse_customer_id(&id)?, config.clone())
        .await?;

    Ok(Json(ExtensionConfigResponse {
        version: version.as_i64(),
        config,
    }))
}

/// GET /customers/:id/extension-config — read a customer's extension rules.
#[tracing::instrument(skip(state))]
pub async fn get_extension_config<S: EventStore + Clone + 'static>(
    State(state): State<Arc<AppState<S>>>,
    Path(id): Path<String>,
) -> Result<Json<ExtensionConfigResponse>, ApiError> {
    let (config, version) = state
        .order_service
        .extension_config(parse_customer_id(&id)?)
        .await?;

    Ok(Json(ExtensionConfigResponse {
        version: version.as_i64(),
        config,
    }))
}

fn parse_customer_id(id: &str) -> Result<CustomerId, ApiError> {
    uuid::Uuid::parse_str(id)
        .map(CustomerId::from_uuid)
        .map_err(|e| ApiError::BadRequest(format!("Invalid customer ID: {e}")))
}
