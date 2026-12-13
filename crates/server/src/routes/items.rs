//! `GET /v1/items`, `POST /v1/items`, `PUT /v1/items` and `GET /v1/items/{id}`: finding, creating,
//! importing and showing work items. Paths address an item by its local id only; a reference
//! travels in the query string or the body, since it holds `/` and `#`.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::de::IntoDeserializer;
use serde::de::value::StrDeserializer;
use serde::{Deserialize, Serialize};

use yw_app::paging::QueueCursor;
use yw_app::records::SourceKey;
use yw_app::use_cases::{
    CreateItemInput, ItemContextInput, ItemListQuery, ItemQuery, UpsertReport,
};
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::import::{
    EdgeRefused, ImportBatch, ItemChange, Listing, PlannedItem, RefusedEdge, ReportedItem,
};
use yw_domain::item::{
    ExternalRef, HintDropped, ItemStatus, Priority, Severity, SourceId, SourceStatus, Stage,
    Summary, Title,
};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{item_in_path, parse, parse_required};
use crate::http::AppState;
use crate::routes::pages::{asked, fitted};
use crate::versions::ClientReads;
use crate::views::items::{ITEM_ANSWER_LIMIT, ItemAnswer, ItemsPageView, LIST_ANSWER_LIMIT};
use crate::views::{ItemView, reply};

/// The query of `GET /v1/items`.
#[derive(Deserialize)]
pub struct ListQuery {
    status: Option<String>,
    stage: Option<String>,
    module: Option<String>,
    severity: Option<String>,
    holder: Option<String>,
    held: Option<String>,
    #[serde(rename = "ref")]
    external_ref: Option<String>,
    limit: Option<String>,
    cursor: Option<String>,
}

impl ListQuery {
    /// Whether the request is answered a page: it asks for one, names a filter only pages take, or
    /// comes from a client that reads pages.
    fn paged(&self, reads: ClientReads) -> bool {
        reads.reads_pages()
            || [
                &self.limit,
                &self.cursor,
                &self.stage,
                &self.module,
                &self.severity,
                &self.held,
            ]
            .iter()
            .any(|given| given.is_some())
    }
}

/// The whole list, in the shape it had before pages.
#[derive(Serialize)]
struct ItemsAnswer {
    items: Vec<ItemView>,
}

/// The project's items. With `ref`, the one item of that reference, or none. A request that is not
/// [paged](ListQuery::paged) is answered every item that matches `status` and `holder`, by id, as
/// `{ "items": [...] }`. Otherwise a page of the items in queue order: `limit` items (20 unless
/// asked, at most 100) after `cursor`, each filter given matching — `stage` (one or several,
/// comma-separated), `status` (`open`, `claimed`, `done`, `dropped`), `module`, `severity`,
/// `holder` (a handle; one no member has matches nothing) and `held` (`true` or `false`). A page
/// never holds more than 16 KiB; one that would holds fewer items and says `shrunk: true`.
///
/// # Errors
/// `invalid_query` or `invalid_request` for a malformed filter; `unknown_module` for a module
/// the project's settings do not list; the answer for the use case's failure.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
    reads: ClientReads,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let Query(query) = query?;
    let status = query
        .status
        .as_deref()
        .map(|text| parse("status", text, parse_status))
        .transpose()?;
    let holder = query
        .holder
        .as_deref()
        .map(|text| parse("holder", text, Handle::parse))
        .transpose()?;
    if query.external_ref.is_some() || !query.paged(reads) {
        let whole = ItemQuery {
            status,
            holder,
            external_ref: query
                .external_ref
                .as_deref()
                .map(|text| parse("ref", text, ExternalRef::parse))
                .transpose()?,
        };
        let items = state.app.list_items.execute(&actor, whole).await?;
        let answer = ItemsAnswer {
            items: items.into_iter().map(ItemView::of).collect(),
        };
        return Ok(reply(StatusCode::OK, &answer));
    }
    let mut stages = query
        .stage
        .as_deref()
        .map(|text| parse("stage", text, parse_stages))
        .transpose()?
        .unwrap_or_default();
    if let Some(status) = status {
        let of_status: BTreeSet<Stage> = Stage::ALL
            .into_iter()
            .filter(|stage| stage.admits(status))
            .collect();
        stages = if stages.is_empty() {
            of_status
        } else {
            stages.intersection(&of_status).copied().collect()
        };
        if stages.is_empty() {
            return Ok(reply(StatusCode::OK, &ItemsPageView::empty()));
        }
    }
    let list = ItemListQuery {
        stages,
        module: query.module,
        severity: query
            .severity
            .as_deref()
            .map(|text| parse("severity", text, Severity::parse))
            .transpose()?,
        holder,
        held: query
            .held
            .as_deref()
            .map(|text| parse("held", text, parse_flag))
            .transpose()?,
    };
    let page = asked(
        query.limit.as_deref(),
        query.cursor.as_deref(),
        QueueCursor::parse,
    )?;
    let items = &state.app.list_items;
    let actor = &actor;
    let list = &list;
    let answer = fitted(page, LIST_ANSWER_LIMIT, move |page| async move {
        items
            .page(actor, list.clone(), page)
            .await
            .map(|found| ItemsPageView::of(found).with_status(status))
    })
    .await?;
    Ok(reply(StatusCode::OK, &answer))
}

/// Stages by their names, comma-separated.
fn parse_stages(text: &str) -> Result<BTreeSet<Stage>, &'static str> {
    text.split(',')
        .map(|name| Stage::parse(name.trim()))
        .collect::<Result<_, _>>()
        .map_err(|_| "a stage is open, claimed, in_review, ready_for_qa or closed")
}

/// `true` or `false`.
fn parse_flag(text: &str) -> Result<bool, &'static str> {
    match text {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err("this filter is true or false"),
    }
}

/// A status by the name it has in every answer.
fn parse_status(text: &str) -> Result<ItemStatus, &'static str> {
    let names: StrDeserializer<'_, serde::de::value::Error> = text.into_deserializer();
    ItemStatus::deserialize(names).map_err(|_| "a status is open, claimed, done or dropped")
}

/// The body of `POST /v1/items`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateBody {
    #[serde(rename = "ref")]
    external_ref: Option<String>,
    title: Option<String>,
    priority: Option<u8>,
    severity: Option<String>,
    module: Option<String>,
    environment: Option<String>,
    work_type: Option<String>,
    summary: Option<String>,
    import_key: Option<String>,
}

#[derive(Serialize)]
struct CreatedAnswer {
    item: ItemView,
    created: bool,
}

/// Creates a work item, or answers the one its reference or import key already names: `201` with
/// `created: true` when this call created it, `200` with `created: false` when it existed. An
/// item without `ref` is local. Its priority places it in the queue; its module, environment and
/// work type are names the project's settings list; only an admin gives an `import_key`.
///
/// # Errors
/// `invalid_json` for a field the body does not take; `invalid_request` naming a missing or
/// invalid field; `forbidden` for an import key from a member who is not an admin;
/// `unknown_module`, `unknown_environment` or `unknown_work_type`; the answer for the use case's
/// refusal (`unlisted_repository`) or failure.
pub async fn create(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<CreateBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body?;
    let mut input = CreateItemInput::new(
        body.external_ref
            .as_deref()
            .map(|text| parse("ref", text, ExternalRef::parse))
            .transpose()?,
        parse_required("title", body.title.as_deref(), Title::parse)?,
    );
    input.priority = body
        .priority
        .map(|number| {
            Priority::new(number).map_err(|reason| ApiError::invalid_field("priority", &reason))
        })
        .transpose()?;
    input.severity = body
        .severity
        .as_deref()
        .map(|text| parse("severity", text, Severity::parse))
        .transpose()?;
    input.module = body.module;
    input.environment = body.environment;
    input.work_type = body.work_type;
    if let Some(text) = body.summary.as_deref() {
        input.summary = parse("summary", text, Summary::parse)?;
    }
    input.import_key = body
        .import_key
        .as_deref()
        .map(|text| parse("import_key", text, SourceKey::parse))
        .transpose()?;
    let created = state.app.create_item.execute(&actor, input).await?;
    let status = if created.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let answer = CreatedAnswer {
        item: ItemView::of(created.item),
        created: created.created,
    };
    Ok(reply(status, &answer))
}

/// The body of `PUT /v1/items`: a batch of an importer.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpsertBody {
    source: Option<String>,
    complete: Option<bool>,
    items: Option<Vec<ReportedBody>>,
}

/// One item of a batch.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportedBody {
    #[serde(rename = "ref")]
    external_ref: Option<String>,
    title: Option<String>,
    closed: Option<bool>,
    blocker: Option<bool>,
    areas_hint: Option<Vec<String>>,
    priority: Option<u8>,
    source_status: Option<String>,
    blocked_by: Option<Vec<String>>,
}

impl ReportedBody {
    /// The item as the domain reads it, each refusal naming the field at fault by its place in the
    /// batch.
    fn reported(self, n: usize) -> Result<ReportedItem, ApiError> {
        let field = |name: &str| format!("items[{n}].{name}");
        let reference = parse_required(
            &field("ref"),
            self.external_ref.as_deref(),
            ExternalRef::parse,
        )?;
        let title = parse_required(&field("title"), self.title.as_deref(), Title::parse)?;
        let listing = if self.blocker.unwrap_or(false) {
            None
        } else {
            Some(Listing {
                areas_hint: self.areas_hint.unwrap_or_default(),
                priority: self
                    .priority
                    .map(|number| {
                        Priority::new(number)
                            .map_err(|reason| ApiError::invalid_field(&field("priority"), &reason))
                    })
                    .transpose()?
                    .unwrap_or_default(),
                source_status: self
                    .source_status
                    .as_deref()
                    .map(|text| parse(&field("source_status"), text, SourceStatus::parse))
                    .transpose()?,
                blocked_by: self
                    .blocked_by
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .map(|(m, text)| {
                        parse(
                            &format!("items[{n}].blocked_by[{m}]"),
                            text,
                            ExternalRef::parse,
                        )
                    })
                    .collect::<Result<_, _>>()?,
            })
        };
        Ok(ReportedItem {
            reference,
            title,
            closed: self.closed.unwrap_or(false),
            listing,
        })
    }
}

#[derive(Serialize)]
struct UpsertAnswer {
    items: Vec<UpsertedView>,
    closed: Vec<ItemId>,
    edges_added: usize,
    edges_removed: usize,
    refused_edges: Vec<RefusedEdgeView>,
}

#[derive(Serialize)]
struct UpsertedView {
    #[serde(rename = "ref")]
    external_ref: ExternalRef,
    /// `created`, `updated`, `unchanged`, `skipped_closed` or `refused`.
    outcome: &'static str,
    id: Option<ItemId>,
    dropped_hints: Vec<DroppedHintView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refusal: Option<RefusalView>,
}

#[derive(Serialize)]
struct DroppedHintView {
    area: String,
    reason: HintDropped,
}

#[derive(Serialize)]
struct RefusalView {
    code: &'static str,
    message: String,
}

#[derive(Serialize)]
struct RefusedEdgeView {
    item: ExternalRef,
    blocked_by: ExternalRef,
    reason: &'static str,
    message: String,
}

impl UpsertAnswer {
    fn of(report: UpsertReport) -> Self {
        Self {
            items: report.items.into_iter().map(UpsertedView::of).collect(),
            closed: report.closed,
            edges_added: report.edges_added,
            edges_removed: report.edges_removed,
            refused_edges: report
                .refused_edges
                .into_iter()
                .map(RefusedEdgeView::of)
                .collect(),
        }
    }
}

impl UpsertedView {
    fn of(planned: PlannedItem) -> Self {
        let id = planned.change.id();
        let (outcome, refusal) = match planned.change {
            ItemChange::Create { .. } => ("created", None),
            ItemChange::Update { .. } => ("updated", None),
            ItemChange::Unchanged { .. } => ("unchanged", None),
            ItemChange::SkippedClosed => ("skipped_closed", None),
            ItemChange::Refused(refused) => {
                let error = ApiError::from(yw_app::AppError::Create(refused));
                (
                    "refused",
                    Some(RefusalView {
                        code: error.code(),
                        message: error.message().to_owned(),
                    }),
                )
            }
        };
        Self {
            external_ref: planned.reference,
            outcome,
            id,
            dropped_hints: planned
                .dropped_hints
                .into_iter()
                .map(|dropped| DroppedHintView {
                    area: dropped.text,
                    reason: dropped.reason,
                })
                .collect(),
            refusal,
        }
    }
}

impl RefusedEdgeView {
    fn of(edge: RefusedEdge) -> Self {
        Self {
            reason: match edge.reason {
                EdgeRefused::UnknownBlocker => "unknown_blocker",
                EdgeRefused::SelfDependency => "self_dependency",
                EdgeRefused::Cycle => "dependency_cycle",
            },
            message: crate::error::sentence(&edge.reason.to_string()),
            item: edge.item,
            blocked_by: edge.blocked_by,
        }
    }
}

/// Creates and updates the items an importer reports, keyed by reference, and replaces each listed
/// item's imported dependencies: `200` with what happened to each item and each refused edge. A
/// claim is completed and its holder told when the item is one of the batch's source that the
/// batch reports closed, listed or carried as a blocker, or that its complete batch leaves out; a
/// claim gives its areas up and its holder is told when the batch moves its item into a state the
/// settings' `free_areas_at` lists; besides that, a batch equal to what is stored changes nothing. Only an admin and the importer
/// may send one; the role is checked before the body is read.
///
/// # Errors
/// `forbidden` for a member; `invalid_request` naming the field at fault; `batch_too_large`,
/// `invalid_batch` or `duplicate_ref` for a batch refused as a whole; the answer for the use case's
/// failure.
pub async fn upsert(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<UpsertBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_import()?;
    let Json(body) = body?;
    let source = body
        .source
        .as_deref()
        .map(|text| parse("source", text, SourceId::parse))
        .transpose()?;
    let items = body
        .items
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(n, item)| item.reported(n))
        .collect::<Result<Vec<_>, _>>()?;
    let batch = ImportBatch::new(source, body.complete.unwrap_or(false), items)
        .map_err(yw_app::AppError::from)?;
    let report = state.app.upsert_items.execute(&actor, batch).await?;
    Ok(reply(StatusCode::OK, &UpsertAnswer::of(report)))
}

/// Shows one work item and its claim, live or stale, beside its context: its fields, stage,
/// summary, holds, pull requests, links, footprints, evidence and newest notes. The answer never
/// holds more than 8 KiB; it leaves out the oldest notes first, and says how many of each list it
/// left out. An item of another project is reported as missing.
///
/// # Errors
/// `not_found` for an id the project has no item of; the answer for the use case's failure.
pub async fn get(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(id) = path?;
    let item = item_in_path(&id)?;
    let view = state.app.get_item.execute(&actor, item).await?;
    let context = state
        .app
        .item_context
        .execute(
            &actor,
            ItemContextInput {
                item,
                notes_budget: ITEM_ANSWER_LIMIT,
            },
        )
        .await?;
    let mut answer = ItemAnswer::of(view, context);
    answer.fit(ITEM_ANSWER_LIMIT);
    Ok(reply(StatusCode::OK, &answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_has_its_name() {
        for (text, status) in [
            ("open", ItemStatus::Open),
            ("claimed", ItemStatus::Claimed),
            ("done", ItemStatus::Done),
            ("dropped", ItemStatus::Dropped),
        ] {
            assert_eq!(parse_status(text), Ok(status));
            assert_eq!(serde_json::to_value(status).unwrap(), text);
        }
        assert!(parse_status("Open").is_err());
    }
}
