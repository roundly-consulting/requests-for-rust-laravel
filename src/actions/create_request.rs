use approvals_for_rust_laravel::{OpenRequest, OpenStagedRequest, OpenWorkflowRequest, approvals};
use laravel::model::create;

use crate::data::NewRequest;
use crate::error::RequestsError;
use crate::events::RequestCreated;
use crate::models::Request;
use crate::support::{committed, draft};

/// Creates a request and opens its approval round, as one unit (the PHP `CreateRequest`): a
/// request whose round failed to open (an unknown preset, an unreachable quorum) must not survive
/// as a request anyone could resolve alone.
///
/// The round comes from a named workflow preset first, then an ad-hoc staged pipeline, then the
/// flat declared approvers under the rule; a request without approvers opens none and resolves
/// on the first decision. Every round expires with the request; a preset's round keeps the
/// preset's own expiry only when the request has no deadline.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateRequest;

impl CreateRequest {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Creates the request; `RequestCreated` fires once it is committed. A listener that fails
    /// after the commit (approvals' `ApprovalRoundOpened`, a host listener on the model) is
    /// reported, and the stored request still comes back.
    ///
    /// # Errors
    ///
    /// [`RequestsError::MixedApprovers`] for flat approvers alongside stages,
    /// [`RequestsError::UnsupportedKey`] for an author or approver key the columns don't hold, and approvals'
    /// refusal to open the round as [`RequestsError::Approvals`].
    pub async fn execute(&self, input: NewRequest) -> Result<Request, RequestsError> {
        let draft = draft::from(&input)?;
        let request = committed::transaction(1, async || {
            let (author_type, author_id) = draft.author.clone().unzip();
            let request = create!(Request {
                status: input.status,
                author_type: author_type,
                author_id: author_id,
                r#type: input.kind.clone(),
                title: input.title.clone(),
                description: input.description.clone(),
                meta: input.meta.clone(),
                require_approvals_from: draft.require_approvals_from.clone(),
                expires_at: draft.expires_at,
            })
            .await?;
            open_round(&request, &input).await?;
            Ok(request)
        })
        .await?;
        RequestCreated {
            request: request.clone(),
        }
        .dispatch()
        .await?;
        Ok(request)
    }
}

async fn open_round(request: &Request, input: &NewRequest) -> Result<(), RequestsError> {
    let subject = request.model_ref();
    if let Some(workflow) = &input.workflow {
        let groups = if input.stage_approvers.is_empty() {
            input.approvers.iter().map(|approver| vec![approver.clone()]).collect()
        } else {
            input.stage_approvers.clone()
        };
        let mut round = OpenWorkflowRequest::new(subject, workflow.clone());
        round.approvers = groups;
        round.expires_at = request.expires_at;
        approvals().await?.open_workflow_request(round).await?;
        return Ok(());
    }
    if !input.stages.is_empty() {
        let mut round = OpenStagedRequest::new(subject, input.stages.clone());
        round.reject_on_stage_rejection = input.reject_on_stage_rejection;
        round.expires_at = request.expires_at;
        approvals().await?.open_staged_request(round).await?;
        return Ok(());
    }
    if input.approvers.is_empty() {
        return Ok(());
    }
    let mut round = OpenRequest::new(subject)
        .from(input.approvers.clone())
        .rule(input.rule, input.quorum);
    round.expires_at = request.expires_at;
    approvals().await?.open_request(round).await?;
    Ok(())
}
