use std::marker::PhantomData;

use tonic::Status;

use crate::{
    db::members::MembersRepository,
    domain::members::{
        CommunicationMethod as StoredMethod, Gender as StoredGender, Member as BaseMember,
        MemberFilters, MemberIdentifier, MemberRole as StoredRole, MemberSearch,
    },
    grpc::{
        database_status, page::Page, timestamp, validate_discord_id, validate_email,
        validate_member_id,
    },
    proto::members::{
        CommunicationMethod as ProtoMethod, GetMemberRequest, ListMembersRequest, Member,
        MemberRole as ProtoRole, MemberRoles, PreferredCommunications, SecondaryEmails,
        admin::{Gender, SensitiveMember},
        get_member_request::Identifier,
    },
};

#[derive(Default)]
pub struct SensitiveFilters {
    pub min_birth_year: Option<i32>,
    pub max_birth_year: Option<i32>,
    pub genders: Vec<StoredGender>,
}

impl SensitiveFilters {
    pub fn is_set(&self) -> bool {
        self.min_birth_year.is_some() || self.max_birth_year.is_some() || !self.genders.is_empty()
    }
}

pub struct SearchPage<T> {
    pub members: Vec<T>,
    pub total: u64,
    pub matching_total: u64,
    pub page: u32,
    pub pages: u64,
}

impl<T> SearchPage<T> {
    pub fn has_next_page(&self) -> bool {
        u64::from(self.page) < self.pages
    }
}

pub struct MembersReader<R, T> {
    repository: R,
    // T lets us lock down which `Member` type to return
    // but Rust compiles generics, so we add this bullshit field
    // so it will compile
    _placeholder: PhantomData<fn() -> T>,
}

impl<R: MembersRepository, T: From<BaseMember>> MembersReader<R, T> {
    pub fn new(repository: R) -> Self {
        Self {
            repository,
            _placeholder: PhantomData,
        }
    }

    pub async fn get(&self, request: GetMemberRequest) -> Result<T, Status> {
        let identifier = match request.identifier {
            Some(Identifier::MemberId(id)) => {
                validate_member_id(id)?;
                MemberIdentifier::Id(id)
            }
            Some(Identifier::Email(email)) => {
                validate_email(&email)?;
                MemberIdentifier::Email(email)
            }
            Some(Identifier::DiscordId(id)) => {
                validate_discord_id(&id)?;
                MemberIdentifier::DiscordId(id)
            }
            None => {
                return Err(Status::invalid_argument("a member identifier is required"));
            }
        };

        self.repository
            .get(identifier)
            .await
            .map_err(database_status)?
            .map(Into::into)
            .ok_or(Status::not_found("member not found"))
    }

    pub async fn list(&self, request: ListMembersRequest) -> Result<(Vec<T>, String), Status> {
        if is_search(&request) {
            return Err(Status::invalid_argument(
                "query, filters and page are not supported when listing by page_token",
            ));
        }

        let page = Page::new(
            request.page_size,
            &request.page_token,
            if request.include_archived { "1" } else { "0" },
        )?;

        let members = self
            .repository
            .list(request.include_archived, page.after(), page.fetch_limit())
            .await
            .map_err(database_status)?;

        let (members, next_page_token) = page.finish(members, |member| member.id);

        Ok((
            members.into_iter().map(Into::into).collect(),
            next_page_token,
        ))
    }

    pub async fn search(
        &self,
        request: ListMembersRequest,
        sensitive: SensitiveFilters,
    ) -> Result<SearchPage<T>, Status> {
        if request.include_archived {
            return Err(Status::invalid_argument(
                "include_archived is not supported with query, filters or page",
            ));
        }
        if !request.page_token.is_empty() {
            return Err(Status::invalid_argument(
                "page_token is not supported with query, filters or page; use page instead",
            ));
        }

        let query = request.query.trim().to_lowercase();
        if query.len() > 256 {
            return Err(Status::invalid_argument("query must be at most 256 bytes"));
        }

        let filters = MemberFilters {
            roles: search_roles(request.roles)?,
            careers: search_values("careers", request.careers)?,
            companies: search_values("companies", request.companies)?,
            industries: search_values("industries", request.industries)?,
            schools: search_values("schools", request.schools)?,
            grad_dates: search_values("grad_dates", request.grad_dates)?,
            genders: sensitive.genders,
            min_birth_year: sensitive.min_birth_year,
            max_birth_year: sensitive.max_birth_year,
        };

        let page_size = match request.page_size {
            0 => 10,
            size if size < 0 => {
                return Err(Status::invalid_argument("page_size must not be negative"));
            }
            size => (size as u32).min(100),
        };

        let search = MemberSearch::new(query, filters, request.page.max(1), page_size)
            .map_err(Status::invalid_argument)?;

        let result = self
            .repository
            .search(search)
            .await
            .map_err(database_status)?;

        Ok(SearchPage {
            members: result.members.into_iter().map(Into::into).collect(),
            total: result.total,
            matching_total: result.matching_total,
            page: result.page,
            pages: result.pages,
        })
    }
}

/// Whether a `ListMembersRequest` asks for a search (page-numbered, filtered)
/// rather than a plain cursor-paged list.
pub fn is_search(request: &ListMembersRequest) -> bool {
    !request.query.trim().is_empty()
        || !request.roles.is_empty()
        || !request.careers.is_empty()
        || !request.companies.is_empty()
        || !request.industries.is_empty()
        || !request.schools.is_empty()
        || !request.grad_dates.is_empty()
        || request.page != 0
}

fn search_values(field: &str, values: Vec<String>) -> Result<Vec<String>, Status> {
    if values.iter().any(|value| value.trim().is_empty()) {
        return Err(Status::invalid_argument(format!(
            "{field} must not contain blank values"
        )));
    }

    Ok(values)
}

fn search_roles(roles: Vec<i32>) -> Result<Vec<StoredRole>, Status> {
    roles.into_iter().try_fold(Vec::new(), |mut roles, role| {
        let role = match ProtoRole::try_from(role) {
            Ok(ProtoRole::Board) => StoredRole::Board,
            Ok(ProtoRole::Mentor) => StoredRole::Mentor,
            Ok(ProtoRole::Mentee) => StoredRole::Mentee,
            Ok(ProtoRole::Donor) => StoredRole::Donor,
            Ok(ProtoRole::Volunteer) => StoredRole::Volunteer,
            Ok(ProtoRole::Googler) => StoredRole::Googler,
            Ok(ProtoRole::RecruitmentLead) => StoredRole::RecruitmentLead,
            _ => return Err(Status::invalid_argument("invalid member role")),
        };
        if !roles.contains(&role) {
            roles.push(role);
        }
        Ok(roles)
    })
}

fn preferences(values: Vec<StoredMethod>) -> Option<PreferredCommunications> {
    if values.is_empty() {
        return None;
    }
    Some(PreferredCommunications {
        values: values.into_iter().map(Into::into).collect(),
    })
}

fn roles(values: Vec<StoredRole>) -> Option<MemberRoles> {
    if values.is_empty() {
        return None;
    }
    Some(MemberRoles {
        values: values.into_iter().map(Into::into).collect(),
    })
}

fn secondary_emails(emails: Vec<String>) -> Option<SecondaryEmails> {
    if emails.is_empty() {
        return None;
    }
    Some(SecondaryEmails { emails })
}

impl From<StoredMethod> for i32 {
    fn from(method: StoredMethod) -> Self {
        let method = match method {
            StoredMethod::Email => ProtoMethod::Email,
            StoredMethod::PhoneNumber => ProtoMethod::PhoneNumber,
            StoredMethod::Discord => ProtoMethod::Discord,
            StoredMethod::Instagram => ProtoMethod::Instagram,
            StoredMethod::LinkedIn => ProtoMethod::LinkedIn,
        };
        method as i32
    }
}

impl From<StoredRole> for i32 {
    fn from(role: StoredRole) -> Self {
        let role = match role {
            StoredRole::Board => ProtoRole::Board,
            StoredRole::Mentee => ProtoRole::Mentee,
            StoredRole::Mentor => ProtoRole::Mentor,
            StoredRole::Donor => ProtoRole::Donor,
            StoredRole::Volunteer => ProtoRole::Volunteer,
            StoredRole::Googler => ProtoRole::Googler,
            StoredRole::RecruitmentLead => ProtoRole::RecruitmentLead,
        };
        role as i32
    }
}

impl From<StoredGender> for i32 {
    fn from(gender: StoredGender) -> Self {
        let gender = match gender {
            StoredGender::Male => Gender::Male,
            StoredGender::Female => Gender::Female,
            StoredGender::NonBinary => Gender::NonBinary,
            StoredGender::Other => Gender::Other,
        };
        gender as i32
    }
}

impl From<BaseMember> for Member {
    fn from(member: BaseMember) -> Self {
        Self {
            member_id: member.id,
            email: member.email,
            first_name: member.first_name,
            last_name: member.last_name,
            joined_at: Some(timestamp(member.joined_at)),
            discord_id: member.discord_id,
            discord_username: member.discord_username,
            updated_at: Some(timestamp(member.updated_at)),
            archived_at: member.archived_at.map(timestamp),
            linkedin_username: member.linkedin_username,
            instagram_username: member.instagram_username,
            career: member.career,
            company: member.company,
            industry: member.industry,
            school: member.school,
            grad_date: member.grad_date,
            roles: roles(member.roles),
            preferred_communications: preferences(member.preferred_communications),
            secondary_emails: secondary_emails(member.secondary_emails),
        }
    }
}

impl From<BaseMember> for SensitiveMember {
    fn from(member: BaseMember) -> Self {
        Self {
            member_id: member.id,
            email: member.email,
            first_name: member.first_name,
            last_name: member.last_name,
            joined_at: Some(timestamp(member.joined_at)),
            discord_id: member.discord_id,
            discord_username: member.discord_username,
            updated_at: Some(timestamp(member.updated_at)),
            archived_at: member.archived_at.map(timestamp),
            linkedin_username: member.linkedin_username,
            instagram_username: member.instagram_username,
            career: member.career,
            company: member.company,
            industry: member.industry,
            school: member.school,
            grad_date: member.grad_date,
            profile: member.profile,
            roles: roles(member.roles),
            preferred_communications: preferences(member.preferred_communications),
            secondary_emails: secondary_emails(member.secondary_emails),
            birth_year: member.birth_year,
            gender: member.gender.map(Into::into),
        }
    }
}

#[cfg(test)]
mod tests {
    use prost::Message;
    use prost_types::{DescriptorProto, FieldDescriptorProto, FileDescriptorSet};

    use tonic::Code;

    use crate::{
        domain::members::MemberRole as StoredRole,
        proto::{FILE_DESCRIPTOR_SET, members::MemberRole},
    };

    use super::search_roles;

    fn message<'a>(set: &'a FileDescriptorSet, package: &str, name: &str) -> &'a DescriptorProto {
        set.file
            .iter()
            .filter(|file| file.package() == package)
            .flat_map(|file| &file.message_type)
            .find(|message| message.name() == name)
            .unwrap_or_else(|| panic!("{package}.{name} is not in the descriptor set"))
    }

    fn shape(field: &FieldDescriptorProto) -> FieldDescriptorProto {
        FieldDescriptorProto {
            oneof_index: None,
            ..field.clone()
        }
    }

    #[test]
    fn sensitive_member_has_every_member_field() {
        let set = FileDescriptorSet::decode(FILE_DESCRIPTOR_SET).unwrap();
        let member = message(&set, "members", "Member");
        let sensitive: Vec<_> = message(&set, "members.admin", "SensitiveMember")
            .field
            .iter()
            .map(shape)
            .collect();

        let missing: Vec<_> = member
            .field
            .iter()
            .filter(|field| !sensitive.contains(&shape(field)))
            .map(|field| format!("{} = {}", field.name(), field.number()))
            .collect();

        assert!(
            missing.is_empty(),
            "SensitiveMember must declare these Member fields with the same name, number, and type: {missing:?}"
        );
    }

    #[test]
    fn public_messages_have_no_sensitive_fields() {
        let set = FileDescriptorSet::decode(FILE_DESCRIPTOR_SET).unwrap();
        for name in [
            "Member",
            "GetMemberRequest",
            "ListMembersRequest",
            "ListMembersResponse",
        ] {
            let leaked: Vec<_> = message(&set, "members", name)
                .field
                .iter()
                .map(|field| field.name())
                .filter(|name| name.contains("gender") || name.contains("birth"))
                .collect();
            assert!(
                leaked.is_empty(),
                "members.{name} exposes sensitive fields: {leaked:?}"
            );
        }
    }

    #[test]
    fn search_roles_deduplicate_and_still_reject_invalid_values() {
        let mentor = MemberRole::Mentor as i32;
        let board = MemberRole::Board as i32;
        assert_eq!(
            search_roles(vec![mentor, board, mentor]).unwrap(),
            [StoredRole::Mentor, StoredRole::Board]
        );
        assert_eq!(
            search_roles(vec![mentor, mentor, 0]).unwrap_err().code(),
            Code::InvalidArgument
        );
    }
}
