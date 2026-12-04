use approvals_for_rust_laravel::{
    ApprovalRequest, ApprovalStatus, NamedApprover, OpenRequest, OpenStagedRequest, OpenWorkflowRequest,
    StageDefinition, approvals,
};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::RequestsError;
use crate::models::Request;
use crate::support::approvers::{Approvers, registry};

/// Opens a fresh approval round for a reopened request whose latest round is over, so it can be
/// decided again (the PHP `RestartApprovalRound`). The round replays the latest one's shape (the
/// same workflow preset, the same stages, or the same named approvers under the same rule)
/// through approvals, so its approvers stay enforced, and it expires with the request (a preset
/// round keeps the preset's own expiry only when the request has no deadline). Decisions from the
/// finished round don't carry over. A request that never had a round, or whose round is still
/// open, is left alone.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RestartApprovalRound;

impl RestartApprovalRound {
    /// The round it opened, if any.
    pub(crate) async fn execute(self, request: &Request) -> Result<Option<ApprovalRequest>, RequestsError> {
        let subject = request.model_ref();
        let Some(latest) = ApprovalRequest::query()
            .filter(ApprovalRequest::of(&subject))
            .filter(ApprovalRequest::kept())
            .order_by(ApprovalRequest::id.desc())
            .first()
            .await?
        else {
            return Ok(None);
        };
        if latest.status == ApprovalStatus::Pending {
            return Ok(None);
        }
        let known = registry().await;
        let stages = if latest.staged {
            latest.stages().await?
        } else {
            Vec::new()
        };

        if let Some(workflow) = &latest.workflow {
            let groups = if latest.staged {
                let mut groups = Vec::new();
                for stage in &stages {
                    groups.push(models(&known, &stage.named_approvers()).await?);
                }
                groups
            } else {
                models(&known, &latest.named_approvers())
                    .await?
                    .into_iter()
                    .map(|approver| vec![approver])
                    .collect()
            };
            let mut round = OpenWorkflowRequest::new(subject, workflow.clone());
            round.approvers = groups;
            round.expires_at = request.expires_at;
            return Ok(Some(approvals().await?.open_workflow_request(round).await?));
        }

        if latest.staged {
            let mut definitions = Vec::new();
            for stage in &stages {
                definitions.push(StageDefinition {
                    approvers: models(&known, &stage.named_approvers()).await?,
                    rule: stage.rule,
                    quorum: stage.quorum,
                    name: stage.name.clone(),
                    required_approvers: stage.required_approvers,
                });
            }
            let mut round = OpenStagedRequest::new(subject, definitions);
            round.reject_on_stage_rejection = latest.reject_on_stage_rejection;
            round.expires_at = request.expires_at;
            return Ok(Some(approvals().await?.open_staged_request(round).await?));
        }

        let mut round = OpenRequest::new(subject)
            .from(models(&known, &latest.named_approvers()).await?)
            .rule(latest.rule, latest.quorum);
        round.expires_at = request.expires_at;
        Ok(Some(approvals().await?.open_request(round).await?))
    }
}

/// The named approvers, each loaded back: one that no longer exists refuses the reopen rather
/// than silently shrinking (or, with every approver gone, opening) the round.
async fn models(known: &Approvers, approvers: &[NamedApprover]) -> Result<Vec<ModelRef>, RequestsError> {
    let mut models = Vec::new();
    for approver in approvers {
        let reference = approver.reference();
        if !known.exists(&reference).await? {
            return Err(RequestsError::ApproverMissing { approver: reference });
        }
        models.push(reference);
    }
    Ok(models)
}
