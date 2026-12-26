pub mod admin;
mod reader;

use tonic::{Request, Response, Status};

use crate::{
    db::members::MembersRepository,
    domain::members::{AutocompleteField, MemberFilters, MemberRole as StoredRole, MemberSearch},
    grpc::database_status,
    proto::members::{
        GetMemberRequest, GetMemberResponse, ListCareersRequest, ListCareersResponse,
        ListCompaniesRequest, ListCompaniesResponse, ListGradDatesRequest, ListGradDatesResponse,
        ListIndustriesRequest, ListIndustriesResponse, ListMembersRequest, ListMembersResponse,
        ListSchoolsRequest, ListSchoolsResponse, Member, MemberRole, members_service_server,
    },
};

use reader::{MembersReader, is_search};

const DEFAULT_AUTOCOMPLETE_LIMIT: u32 = 10;
const MAX_AUTOCOMPLETE_LIMIT: u32 = 50;

pub use members_service_server::MembersServiceServer;

pub struct MembersService<R> {
    repository: R,
    reader: MembersReader<R, Member>,
}

impl<R: MembersRepository> MembersService<R> {
    pub fn new(repository: R) -> Self
    where
        R: Clone,
    {
        Self {
            reader: MembersReader::new(repository.clone()),
            repository,
        }
    }

    async fn search(&self, request: ListMembersRequest) -> Result<ListMembersResponse, Status> {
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

        Ok(ListMembersResponse {
            members: result.members.into_iter().map(Into::into).collect(),
            next_page_token: String::new(),
            total: result.total,
            matching_total: result.matching_total,
            page: result.page,
            pages: result.pages,
            has_next_page: u64::from(result.page) < result.pages,
        })
    }

    async fn autocomplete(
        &self,
        field: AutocompleteField,
        query: String,
        limit: u32,
    ) -> Result<Vec<String>, Status> {
        let limit = match limit {
            0 => DEFAULT_AUTOCOMPLETE_LIMIT,
            limit => limit.min(MAX_AUTOCOMPLETE_LIMIT),
        };

        self.repository
            .autocomplete(field, query, i64::from(limit))
            .await
            .map_err(database_status)
    }
}

#[tonic::async_trait]
impl<R: MembersRepository> members_service_server::MembersService for MembersService<R> {
    async fn get_member(
        &self,
        request: Request<GetMemberRequest>,
    ) -> Result<Response<GetMemberResponse>, Status> {
        let member = self.reader.get(request.into_inner()).await?;

        Ok(GetMemberResponse {
            member: Some(member),
        }
        .into())
    }

    async fn list_members(
        &self,
        request: Request<ListMembersRequest>,
    ) -> Result<Response<ListMembersResponse>, Status> {
        let request = request.into_inner();

        if !is_search(&request) {
            let (members, next_page_token) = self.reader.list(request).await?;

            return Ok(ListMembersResponse {
                members,
                next_page_token,
                ..Default::default()
            }
            .into());
        }

        Ok(self.search(request).await?.into())
    }

    async fn list_careers(
        &self,
        request: Request<ListCareersRequest>,
    ) -> Result<Response<ListCareersResponse>, Status> {
        let request = request.into_inner();
        let careers = self
            .autocomplete(AutocompleteField::Career, request.query, request.limit)
            .await?;

        Ok(ListCareersResponse { careers }.into())
    }

    async fn list_companies(
        &self,
        request: Request<ListCompaniesRequest>,
    ) -> Result<Response<ListCompaniesResponse>, Status> {
        let request = request.into_inner();
        let companies = self
            .autocomplete(AutocompleteField::Company, request.query, request.limit)
            .await?;

        Ok(ListCompaniesResponse { companies }.into())
    }

    async fn list_industries(
        &self,
        request: Request<ListIndustriesRequest>,
    ) -> Result<Response<ListIndustriesResponse>, Status> {
        let request = request.into_inner();
        let industries = self
            .autocomplete(AutocompleteField::Industry, request.query, request.limit)
            .await?;

        Ok(ListIndustriesResponse { industries }.into())
    }
    async fn list_schools(
        &self,
        request: Request<ListSchoolsRequest>,
    ) -> Result<Response<ListSchoolsResponse>, Status> {
        let request = request.into_inner();
        let schools = self
            .autocomplete(AutocompleteField::School, request.query, request.limit)
            .await?;

        Ok(ListSchoolsResponse { schools }.into())
    }
    async fn list_grad_dates(
        &self,
        request: Request<ListGradDatesRequest>,
    ) -> Result<Response<ListGradDatesResponse>, Status> {
        let request = request.into_inner();
        let grad_dates = self
            .autocomplete(AutocompleteField::GradDate, request.query, request.limit)
            .await?;

        Ok(ListGradDatesResponse { grad_dates }.into())
    }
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
        let role = match MemberRole::try_from(role) {
            Ok(MemberRole::Board) => StoredRole::Board,
            Ok(MemberRole::Mentor) => StoredRole::Mentor,
            Ok(MemberRole::Mentee) => StoredRole::Mentee,
            Ok(MemberRole::Donor) => StoredRole::Donor,
            Ok(MemberRole::Volunteer) => StoredRole::Volunteer,
            Ok(MemberRole::Googler) => StoredRole::Googler,
            Ok(MemberRole::RecruitmentLead) => StoredRole::RecruitmentLead,
            _ => return Err(Status::invalid_argument("invalid member role")),
        };
        if !roles.contains(&role) {
            roles.push(role);
        }
        Ok(roles)
    })
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;
    use tonic::Code;

    use crate::{
        db::members::fake::FakeMembersRepository, domain::members::Member as StoredMember,
        proto::members::get_member_request::Identifier,
    };

    use super::{members_service_server::MembersService as _, *};

    fn disconnected_service() -> MembersService<FakeMembersRepository> {
        MembersService::new(FakeMembersRepository::Unavailable)
    }

    #[tokio::test]
    async fn education_autocomplete_matches_and_ranks_stored_text() {
        let mut members: Vec<_> = (1..=3).map(stored).collect();
        for (member, value) in members
            .iter_mut()
            .zip(["Spring 2028", "Spring 2028", "Spring 2029"])
        {
            member.school = Some(value.into());
            member.grad_date = Some(value.into());
        }
        let service = MembersService::new(FakeMembersRepository::Stored(members));
        let schools = service
            .list_schools(Request::new(ListSchoolsRequest {
                query: "SPRING".into(),
                limit: 1,
            }))
            .await
            .unwrap()
            .into_inner()
            .schools;
        assert_eq!(schools, ["Spring 2028"]);
        let dates = service
            .list_grad_dates(Request::new(ListGradDatesRequest {
                query: "spring".into(),
                limit: 0,
            }))
            .await
            .unwrap()
            .into_inner()
            .grad_dates;
        assert_eq!(dates, ["Spring 2028", "Spring 2029"]);
    }

    #[tokio::test]
    async fn rejects_invalid_requests_before_querying() {
        let service = disconnected_service();

        for identifier in [
            None,
            Some(Identifier::MemberId(0)),
            Some(Identifier::MemberId(-1)),
            Some(Identifier::Email(" \t".into())),
            Some(Identifier::Email("not-an-email".into())),
            Some(Identifier::Email("member@".into())),
            Some(Identifier::DiscordId("abc".into())),
            Some(Identifier::DiscordId("-1".into())),
            Some(Identifier::DiscordId("+1".into())),
            Some(Identifier::DiscordId("1.5".into())),
            Some(Identifier::DiscordId("0".into())),
            Some(Identifier::DiscordId("18446744073709551616".into())),
            Some(Identifier::DiscordId(String::new())),
        ] {
            let error = service
                .get_member(Request::new(GetMemberRequest { identifier }))
                .await
                .unwrap_err();
            assert_eq!(error.code(), Code::InvalidArgument);
        }

        for request in [
            ListMembersRequest {
                page_size: -1,
                ..Default::default()
            },
            ListMembersRequest {
                page_token: "invalid".into(),
                ..Default::default()
            },
            ListMembersRequest {
                page_token: "!".repeat(24),
                ..Default::default()
            },
            ListMembersRequest {
                page_token: "2:1".into(),
                ..Default::default()
            },
            ListMembersRequest {
                page_token: "1:1".into(),
                include_archived: false,
                ..Default::default()
            },
        ] {
            let error = service
                .list_members(Request::new(request))
                .await
                .unwrap_err();
            assert_eq!(error.code(), Code::InvalidArgument);
        }
    }

    #[tokio::test]
    async fn invalid_identifiers_report_the_field_and_reason() {
        let service = disconnected_service();

        for (identifier, message) in [
            (None, "a member identifier is required"),
            (
                Some(Identifier::MemberId(0)),
                "member_id must be a positive integer",
            ),
            (
                Some(Identifier::Email("invalid".into())),
                "email must be a valid email address",
            ),
            (
                Some(Identifier::DiscordId("abc".into())),
                "discord_id must be a positive unsigned 64-bit integer containing only digits",
            ),
        ] {
            let error = service
                .get_member(Request::new(GetMemberRequest { identifier }))
                .await
                .unwrap_err();
            assert_eq!(error.code(), Code::InvalidArgument);
            assert_eq!(error.message(), message);
        }
    }

    #[tokio::test]
    async fn database_errors_return_sanitized_statuses() {
        let service = disconnected_service();

        let error = service
            .get_member(Request::new(GetMemberRequest {
                identifier: Some(Identifier::MemberId(1)),
            }))
            .await
            .unwrap_err();
        assert_eq!(error.code(), Code::Unavailable);
        assert_eq!(error.message(), "database unavailable");

        let error = service
            .list_members(Request::new(ListMembersRequest::default()))
            .await
            .unwrap_err();
        assert_eq!(error.code(), Code::Unavailable);

        let error = database_status(sqlx::Error::ColumnNotFound("private column".into()));
        assert_eq!(error.code(), Code::Internal);
        assert_eq!(error.message(), "database operation failed");
    }

    #[tokio::test]
    async fn valid_identifiers_reach_the_repository() {
        let service = disconnected_service();

        for identifier in [
            Identifier::MemberId(1),
            Identifier::Email("member+tag@example.com".into()),
            Identifier::DiscordId("18446744073709551615".into()),
        ] {
            let error = service
                .get_member(Request::new(GetMemberRequest {
                    identifier: Some(identifier),
                }))
                .await
                .unwrap_err();
            assert_eq!(error.code(), Code::Unavailable);
        }
    }

    fn stored(id: i32) -> StoredMember {
        StoredMember {
            id,
            email: format!("m{id}@example.org"),
            first_name: "First".into(),
            last_name: "Last".into(),
            joined_at: DateTime::UNIX_EPOCH,
            discord_id: Some(id.to_string()),
            discord_username: Some(format!("member{id}")),
            linkedin_username: None,
            instagram_username: None,
            career: None,
            company: None,
            industry: None,
            school: Some("Example University".into()),
            grad_date: Some("Spring 2028".into()),
            profile: Some("admin notes".into()),
            roles: vec![],
            preferred_communications: vec![],
            updated_at: DateTime::UNIX_EPOCH,
            archived_at: (id == 3).then_some(DateTime::UNIX_EPOCH),
            secondary_emails: vec![format!("secondary{id}@example.org")],
        }
    }

    #[tokio::test]
    async fn stored_members_are_found_and_paged() {
        let service =
            MembersService::new(FakeMembersRepository::Stored((1..=3).map(stored).collect()));

        for identifier in [
            Identifier::MemberId(2),
            Identifier::Email("m2@example.org".into()),
            Identifier::DiscordId("2".into()),
        ] {
            let member = service
                .get_member(Request::new(GetMemberRequest {
                    identifier: Some(identifier),
                }))
                .await
                .unwrap()
                .into_inner()
                .member
                .unwrap();

            assert_eq!(member.school.as_deref(), Some("Example University"));
            assert_eq!(member.grad_date.as_deref(), Some("Spring 2028"));
            assert_eq!(member.member_id, 2);
            assert_eq!(member.discord_username.as_deref(), Some("member2"));
            assert_eq!(member.joined_at, Some(prost_types::Timestamp::default()));
            assert_eq!(member.archived_at, None);
        }

        let error = service
            .get_member(Request::new(GetMemberRequest {
                identifier: Some(Identifier::MemberId(9)),
            }))
            .await
            .unwrap_err();
        assert_eq!(error.code(), Code::NotFound);
        assert_eq!(error.message(), "member not found");

        for (include_archived, expected) in [(false, vec![1, 2]), (true, vec![1, 2, 3])] {
            let mut ids = Vec::new();
            let mut page_token = String::new();

            loop {
                let page = service
                    .list_members(Request::new(ListMembersRequest {
                        include_archived,
                        page_size: 1,
                        page_token,
                        ..Default::default()
                    }))
                    .await
                    .unwrap()
                    .into_inner();

                for member in &page.members {
                    assert_eq!(member.school.as_deref(), Some("Example University"));
                    assert_eq!(member.grad_date.as_deref(), Some("Spring 2028"));
                }
                ids.extend(page.members.iter().map(|member| member.member_id));
                page_token = page.next_page_token;

                if page_token.is_empty() {
                    break;
                }
            }

            assert_eq!(ids, expected);
        }
    }

    #[tokio::test]
    async fn search_filters_before_pagination_and_preserves_total() {
        let mut rows: Vec<_> = (1..=30).map(stored).collect();
        for row in &mut rows {
            row.first_name = if row.id % 2 == 0 { "Alice" } else { "Bob" }.into();
            row.roles = vec![crate::domain::members::MemberRole::Mentor];
        }
        let service = MembersService::new(FakeMembersRepository::Stored(rows));
        let response = service
            .list_members(Request::new(ListMembersRequest {
                query: " ALI ".into(),
                roles: vec![MemberRole::Mentor as i32],
                page: 2,
                page_size: 10,
                ..Default::default()
            }))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(response.total, 29);
        assert_eq!(response.matching_total, 15);
        assert_eq!(response.page, 2);
        assert_eq!(response.pages, 2);
        assert!(!response.has_next_page);
        assert_eq!(
            response
                .members
                .iter()
                .map(|m| m.member_id)
                .collect::<Vec<_>>(),
            [10, 8, 6, 4, 2]
        );
        let empty = service
            .list_members(Request::new(ListMembersRequest {
                query: "unknown".into(),
                page: 99,
                ..Default::default()
            }))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(empty.total, 29);
        assert_eq!(empty.matching_total, 0);
        assert_eq!(empty.page, 1);
        assert_eq!(empty.pages, 1);
        assert!(!empty.has_next_page);
        assert!(empty.members.is_empty());
    }

    #[tokio::test]
    async fn search_validates_filters_before_querying() {
        for request in [
            ListMembersRequest {
                roles: vec![0],
                ..Default::default()
            },
            ListMembersRequest {
                roles: vec![99],
                ..Default::default()
            },
            ListMembersRequest {
                careers: vec![" ".into()],
                ..Default::default()
            },
            ListMembersRequest {
                schools: vec!["Hunter".into()],
                include_archived: true,
                ..Default::default()
            },
            ListMembersRequest {
                query: "x".repeat(257),
                ..Default::default()
            },
            ListMembersRequest {
                query: "ali".into(),
                include_archived: true,
                ..Default::default()
            },
            ListMembersRequest {
                query: "ali".into(),
                page_token: "1:0".into(),
                ..Default::default()
            },
            ListMembersRequest {
                page: 1,
                page_size: -1,
                ..Default::default()
            },
        ] {
            let error = disconnected_service()
                .list_members(Request::new(request))
                .await
                .unwrap_err();
            assert_eq!(error.code(), Code::InvalidArgument);
        }

        let error = disconnected_service()
            .list_members(Request::new(ListMembersRequest {
                query: "ali".into(),
                roles: vec![MemberRole::Mentor as i32],
                ..Default::default()
            }))
            .await
            .unwrap_err();
        assert_eq!(error.code(), Code::Unavailable);
    }

    #[tokio::test]
    async fn blank_query_uses_cursor_listing() {
        let service =
            MembersService::new(FakeMembersRepository::Stored((1..=3).map(stored).collect()));
        let response = service
            .list_members(Request::new(ListMembersRequest {
                query: "  ".into(),
                page_size: 1,
                ..Default::default()
            }))
            .await
            .unwrap()
            .into_inner();

        assert_eq!(response.next_page_token, "0:1");
        assert_eq!(response.page, 0);
    }

    #[tokio::test]
    async fn search_matches_member_id_exactly() {
        let mut rows: Vec<_> = (1..=12).map(stored).collect();
        for row in &mut rows {
            row.discord_id = None;
        }
        let service = MembersService::new(FakeMembersRepository::Stored(rows));
        let response = service
            .list_members(Request::new(ListMembersRequest {
                query: "1".into(),
                ..Default::default()
            }))
            .await
            .unwrap()
            .into_inner();

        let ids: Vec<_> = response.members.iter().map(|m| m.member_id).collect();
        assert_eq!(ids, [1]);
    }

    #[tokio::test]
    async fn search_returns_page_metadata_for_first_middle_and_last_pages() {
        let service = MembersService::new(FakeMembersRepository::Stored(
            (1..=31).map(stored).collect(),
        ));
        for (page, has_next_page) in [(1, true), (2, true), (3, false)] {
            let response = service
                .list_members(Request::new(ListMembersRequest {
                    page,
                    page_size: 10,
                    ..Default::default()
                }))
                .await
                .unwrap()
                .into_inner();
            assert_eq!(response.pages, 3);
            assert_eq!(response.has_next_page, has_next_page);
            assert_eq!(response.page, page);
            assert_eq!(response.members.len(), 10);
        }
    }

    #[tokio::test]
    async fn donor_and_volunteer_filters_return_matching_members() {
        let mut rows: Vec<_> = (1..=5).map(stored).collect();
        rows[0].roles = vec![StoredRole::Donor];
        rows[1].roles = vec![StoredRole::Volunteer];
        rows[3].roles = vec![StoredRole::Mentor];
        // A mentor who also donates matches both filters.
        rows[4].roles = vec![StoredRole::Mentor, StoredRole::Donor];
        let service = MembersService::new(FakeMembersRepository::Stored(rows));

        for (roles, expected) in [
            (vec![MemberRole::Donor], vec![5, 1]),
            (vec![MemberRole::Volunteer], vec![2]),
            (
                vec![MemberRole::Donor, MemberRole::Volunteer],
                vec![5, 2, 1],
            ),
        ] {
            let response = service
                .list_members(Request::new(ListMembersRequest {
                    roles: roles.into_iter().map(|role| role as i32).collect(),
                    page: 1,
                    ..Default::default()
                }))
                .await
                .unwrap()
                .into_inner();
            let ids: Vec<_> = response.members.iter().map(|m| m.member_id).collect();
            assert_eq!(ids, expected);
        }
    }

    #[tokio::test]
    async fn googler_and_recruitment_lead_filters_combine_with_other_tags() {
        let mut rows: Vec<_> = (1..=5).map(stored).collect();
        rows[0].roles = vec![StoredRole::Googler];
        rows[1].roles = vec![StoredRole::RecruitmentLead, StoredRole::Mentor];
        rows[3].roles = vec![StoredRole::Donor];
        rows[4].roles = vec![StoredRole::Googler, StoredRole::RecruitmentLead];
        let service = MembersService::new(FakeMembersRepository::Stored(rows));

        for (roles, expected) in [
            (vec![MemberRole::Googler], vec![5, 1]),
            (vec![MemberRole::RecruitmentLead], vec![5, 2]),
            (
                vec![MemberRole::Googler, MemberRole::RecruitmentLead],
                vec![5, 2, 1],
            ),
            (vec![MemberRole::Googler, MemberRole::Donor], vec![5, 4, 1]),
            (vec![MemberRole::Mentor], vec![2]),
        ] {
            let response = service
                .list_members(Request::new(ListMembersRequest {
                    roles: roles.into_iter().map(|role| role as i32).collect(),
                    page: 1,
                    ..Default::default()
                }))
                .await
                .unwrap()
                .into_inner();

            let ids: Vec<_> = response.members.iter().map(|m| m.member_id).collect();
            assert_eq!(ids, expected);
        }
    }

    #[tokio::test]
    async fn company_autocomplete_matches_and_ranks_stored_text() {
        let mut rows: Vec<_> = (1..=4).map(stored).collect();
        for (row, company) in rows
            .iter_mut()
            .zip(["Google", "Example Bank", "Google", "Good Co"])
        {
            row.company = Some(company.into());
        }
        let service = MembersService::new(FakeMembersRepository::Stored(rows));

        for (query, limit, expected) in [
            ("GOO", 0, vec!["Google", "Good Co"]),
            ("", 1, vec!["Google"]),
            ("bank", 0, vec!["Example Bank"]),
        ] {
            let companies = service
                .list_companies(Request::new(ListCompaniesRequest {
                    query: query.into(),
                    limit,
                }))
                .await
                .unwrap()
                .into_inner()
                .companies;
            assert_eq!(companies, expected);
        }
    }

    #[tokio::test]
    async fn school_and_grad_date_autocomplete_skip_blank_values() {
        let mut rows: Vec<_> = (1..=3).map(stored).collect();
        for (row, (school, grad_date)) in
            rows.iter_mut()
                .zip([("", " "), ("  ", ""), ("Hunter", "Spring 2028")])
        {
            row.school = Some(school.into());
            row.grad_date = Some(grad_date.into());
        }
        let service = MembersService::new(FakeMembersRepository::Stored(rows));

        let schools = service
            .list_schools(Request::new(ListSchoolsRequest::default()))
            .await
            .unwrap()
            .into_inner()
            .schools;
        assert_eq!(schools, ["Hunter"]);

        let grad_dates = service
            .list_grad_dates(Request::new(ListGradDatesRequest::default()))
            .await
            .unwrap()
            .into_inner()
            .grad_dates;
        assert_eq!(grad_dates, ["Spring 2028"]);
    }

    #[tokio::test]
    async fn autocomplete_field_filters_match_whole_values_and_combine() {
        let mut rows: Vec<_> = (1..=4).map(stored).collect();
        for (row, (career, company, industry, school, grad_date)) in rows.iter_mut().zip([
            (
                "Software Engineer",
                "Google",
                "Technology",
                "Hunter",
                "Spring 2028",
            ),
            ("Recruiter", "Google", "Technology", "Baruch", "Spring 2029"),
            (
                "Senior Software Engineer",
                "Example Bank",
                "Finance",
                "Hunter",
                "Fall 2028",
            ),
            (
                "Recruiter",
                "Google Cloud",
                "Finance",
                "Hunter",
                "Spring 2028",
            ),
        ]) {
            row.archived_at = None;
            row.career = Some(career.into());
            row.company = Some(company.into());
            row.industry = Some(industry.into());
            row.school = Some(school.into());
            row.grad_date = Some(grad_date.into());
        }
        rows[3].roles = vec![StoredRole::Mentor];
        rows.push(StoredMember {
            career: None,
            company: None,
            industry: None,
            school: None,
            grad_date: None,
            ..stored(5)
        });
        let service = MembersService::new(FakeMembersRepository::Stored(rows));
        let values = |values: &[&str]| values.iter().map(|v| v.to_string()).collect::<Vec<_>>();

        for (request, expected) in [
            (
                ListMembersRequest {
                    careers: values(&["software engineer"]),
                    ..Default::default()
                },
                vec![1],
            ),
            (
                ListMembersRequest {
                    careers: values(&["Software Engineer", "Recruiter"]),
                    ..Default::default()
                },
                vec![4, 2, 1],
            ),
            (
                ListMembersRequest {
                    companies: values(&["google"]),
                    ..Default::default()
                },
                vec![2, 1],
            ),
            (
                ListMembersRequest {
                    companies: values(&["Google"]),
                    careers: values(&["Recruiter"]),
                    ..Default::default()
                },
                vec![2],
            ),
            (
                ListMembersRequest {
                    industries: values(&["Technology"]),
                    ..Default::default()
                },
                vec![2, 1],
            ),
            (
                ListMembersRequest {
                    schools: values(&["Hunter"]),
                    ..Default::default()
                },
                vec![4, 3, 1],
            ),
            (
                ListMembersRequest {
                    grad_dates: values(&["Spring 2028"]),
                    ..Default::default()
                },
                vec![4, 1],
            ),
            (
                ListMembersRequest {
                    careers: values(&["Recruiter"]),
                    industries: values(&["Finance"]),
                    roles: vec![MemberRole::Mentor as i32],
                    ..Default::default()
                },
                vec![4],
            ),
            (
                ListMembersRequest {
                    careers: values(&["Recruiter"]),
                    schools: values(&["Unknown"]),
                    ..Default::default()
                },
                vec![],
            ),
        ] {
            let response = service
                .list_members(Request::new(request))
                .await
                .unwrap()
                .into_inner();

            let ids: Vec<_> = response.members.iter().map(|m| m.member_id).collect();
            assert_eq!(ids, expected);
            assert_eq!(response.matching_total, expected.len() as u64);
        }
    }

    #[tokio::test]
    async fn members_with_several_roles_match_each_role_once() {
        let mut rows: Vec<_> = (1..=2).map(stored).collect();
        rows[0].roles = vec![StoredRole::Mentor, StoredRole::Donor];
        rows[1].roles = vec![StoredRole::Mentor];
        let service = MembersService::new(FakeMembersRepository::Stored(rows));

        for (roles, expected) in [
            (vec![MemberRole::Mentor], vec![2, 1]),
            (vec![MemberRole::Donor], vec![1]),
            (vec![MemberRole::Mentor, MemberRole::Donor], vec![2, 1]),
        ] {
            let response = service
                .list_members(Request::new(ListMembersRequest {
                    roles: roles.into_iter().map(|role| role as i32).collect(),
                    page: 1,
                    ..Default::default()
                }))
                .await
                .unwrap()
                .into_inner();
            let ids: Vec<_> = response.members.iter().map(|m| m.member_id).collect();
            assert_eq!(ids, expected);
            assert_eq!(response.matching_total, expected.len() as u64);
        }

        let response = service
            .list_members(Request::new(ListMembersRequest {
                roles: vec![MemberRole::Donor as i32],
                page: 1,
                ..Default::default()
            }))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(
            response.members[0].roles.as_ref().unwrap().values,
            [MemberRole::Mentor as i32, MemberRole::Donor as i32]
        );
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

    #[tokio::test]
    async fn search_normalizes_zero_pagination_before_repository_calls() {
        let service = MembersService::new(FakeMembersRepository::Stored(vec![stored(1)]));
        let response = service
            .list_members(Request::new(ListMembersRequest {
                query: "first".into(),
                ..Default::default()
            }))
            .await
            .unwrap()
            .into_inner();

        assert_eq!(response.page, 1);
        assert_eq!(response.members.len(), 1);
    }
}
