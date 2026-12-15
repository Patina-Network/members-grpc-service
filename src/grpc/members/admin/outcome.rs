use prost_types::FieldMask;

use crate::{
    domain::members::OperationOutcome,
    proto::members::admin::{
        MemberArchived, MemberCreated, MemberUnchanged, MemberUpdated,
        member_operation_result::Outcome,
    },
};

impl From<OperationOutcome> for Outcome {
    fn from(value: OperationOutcome) -> Self {
        match value {
            OperationOutcome::Created(member) => Outcome::Created(MemberCreated {
                member: Some(member.into()),
            }),
            OperationOutcome::Archived(member) => Outcome::Archived(MemberArchived {
                member: Some(member.into()),
            }),
            OperationOutcome::Unchanged(member) => Outcome::Unchanged(MemberUnchanged {
                member: Some(member.into()),
            }),
            OperationOutcome::Updated { before, after } => {
                Outcome::Updated(Box::new(MemberUpdated {
                    changed_fields: Some(FieldMask {
                        paths: before
                            .changed_fields(&after)
                            .into_iter()
                            .map(str::to_owned)
                            .collect(),
                    }),
                    before: Some((*before).into()),
                    after: Some((*after).into()),
                }))
            }
        }
    }
}
