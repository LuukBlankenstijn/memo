use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::header::{CONTENT_TYPE, ETAG, LOCATION};
use reqwest::{Method, StatusCode, Url};
use roxmltree::{Document, Node};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 5;
const DAV: &str = "DAV:";
const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const XML: &str = "application/xml; charset=utf-8";
const ICALENDAR: &str = "text/calendar; charset=utf-8";

const PRINCIPAL_QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;
const HOME_QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/></d:prop></d:propfind>"#;
const MEMBERS_QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getetag/></d:prop></d:propfind>"#;

#[derive(Debug)]
pub enum DavError {
    Unavailable(String),
    Denied(String),
    Failed(String),
    ForeignHost(String),
}

impl std::fmt::Display for DavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DavError::Unavailable(detail) => write!(f, "CalDAV server unavailable: {detail}"),
            DavError::Denied(detail) => write!(f, "CalDAV server refused access: {detail}"),
            DavError::Failed(detail) | DavError::ForeignHost(detail) => f.write_str(detail),
        }
    }
}

pub struct Member {
    pub url: Url,
    pub name: String,
    pub etag: Option<String>,
}

pub enum Created {
    New,
    Exists,
    ParentMissing,
}

pub enum Precondition {
    Absent,
    Matches(Option<String>),
}

pub enum Stored {
    Written(Option<String>),
    Conflict,
    Refused(String),
}

struct Reply {
    status: StatusCode,
    url: Url,
    etag: Option<String>,
    body: String,
}

impl Reply {
    fn failure(&self, method: &Method) -> DavError {
        let detail = format!("{method} {} answered {}", self.url, self.status);
        match self.status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => DavError::Denied(detail),
            _ => DavError::Failed(detail),
        }
    }
}

pub struct Dav {
    client: Client,
    base: Url,
    username: String,
    password: String,
}

impl Dav {
    pub fn new(base: &Url, username: &str, password: &str) -> Result<Dav, DavError> {
        let client = Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| {
                DavError::Failed(format!("cannot set up the CalDAV client: {error:?}"))
            })?;
        Ok(Dav {
            client,
            base: base.clone(),
            username: username.to_string(),
            password: password.to_string(),
        })
    }

    pub fn serves(&self, url: &Url) -> bool {
        url.origin() == self.base.origin()
    }

    fn send(
        &self,
        method: &Method,
        url: &Url,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<Reply, DavError> {
        let mut url = url.clone();
        for _ in 0..=MAX_REDIRECTS {
            if !self.serves(&url) {
                return Err(DavError::ForeignHost(format!(
                    "{url} is not on the host of calendar.url ({}); refusing to send the password there, set calendar.url to that host instead",
                    self.base.origin().ascii_serialization()
                )));
            }
            let mut request = self
                .client
                .request(method.clone(), url.clone())
                .basic_auth(&self.username, Some(&self.password));
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            if let Some(body) = body {
                request = request.body(body.to_string());
            }
            let response = request
                .send()
                .map_err(|error| DavError::Unavailable(error.to_string()))?;
            let status = response.status();
            if status.is_redirection()
                && let Some(location) = response.headers().get(LOCATION)
            {
                let next = location
                    .to_str()
                    .ok()
                    .and_then(|location| url.join(location).ok())
                    .ok_or_else(|| {
                        DavError::Failed(format!("{url} redirected to an invalid location"))
                    })?;
                url = next;
                continue;
            }
            if status.is_server_error() || status == StatusCode::INSUFFICIENT_STORAGE {
                return Err(DavError::Unavailable(format!(
                    "{method} {url} answered {status}"
                )));
            }
            if status == StatusCode::UNAUTHORIZED {
                return Err(DavError::Denied(format!(
                    "{method} {url} answered {status}"
                )));
            }
            let etag = response
                .headers()
                .get(ETAG)
                .and_then(|etag| etag.to_str().ok())
                .map(str::to_string);
            let body = response
                .text()
                .map_err(|error| DavError::Unavailable(error.to_string()))?;
            return Ok(Reply {
                status,
                url,
                etag,
                body,
            });
        }
        Err(DavError::Failed(format!("{url}: too many redirects")))
    }

    fn propfind(&self, url: &Url, depth: &str, query: &str) -> Result<Option<Reply>, DavError> {
        let method = Method::from_bytes(b"PROPFIND").expect("PROPFIND is a valid method");
        let reply = self.send(
            &method,
            url,
            &[("Depth", depth), (CONTENT_TYPE.as_str(), XML)],
            Some(query),
        )?;
        match reply.status {
            StatusCode::MULTI_STATUS => Ok(Some(reply)),
            StatusCode::NOT_FOUND => Ok(None),
            _ => Err(reply.failure(&method)),
        }
    }

    fn linked(
        &self,
        url: &Url,
        query: &str,
        namespace: &str,
        name: &str,
    ) -> Result<Option<Url>, DavError> {
        let Some(reply) = self.propfind(url, "0", query)? else {
            return Ok(None);
        };
        let document = parse(&reply)?;
        Ok(document
            .descendants()
            .find(|node| node.has_tag_name((namespace, name)))
            .and_then(|property| child_text(property, "href"))
            .and_then(|href| reply.url.join(href).ok()))
    }

    pub fn discover(&self, base: &Url) -> Result<Url, DavError> {
        let well_known = base
            .join("/.well-known/caldav")
            .expect("an absolute path joins any base URL");
        let advertised =
            match self.linked(&well_known, PRINCIPAL_QUERY, DAV, "current-user-principal") {
                Err(DavError::Failed(_)) => None,
                other => other?,
            };
        let principal = match advertised {
            Some(principal) => principal,
            None => self
                .linked(base, PRINCIPAL_QUERY, DAV, "current-user-principal")?
                .ok_or_else(|| {
                    DavError::Failed(format!("{base} names no current-user-principal"))
                })?,
        };
        let home = self
            .linked(&principal, HOME_QUERY, CALDAV, "calendar-home-set")?
            .ok_or_else(|| DavError::Failed(format!("{principal} names no calendar-home-set")))?;
        Ok(as_collection(home))
    }

    pub fn exists(&self, url: &Url) -> Result<bool, DavError> {
        Ok(self.propfind(url, "0", MEMBERS_QUERY)?.is_some())
    }

    pub fn members(&self, collection: &Url) -> Result<Option<Vec<Member>>, DavError> {
        let Some(reply) = self.propfind(collection, "1", MEMBERS_QUERY)? else {
            return Ok(None);
        };
        let document = parse(&reply)?;
        let members = document
            .descendants()
            .filter(|node| node.has_tag_name((DAV, "response")))
            .filter(|response| {
                !response
                    .descendants()
                    .any(|node| node.has_tag_name((DAV, "collection")))
            })
            .filter_map(|response| {
                let url = reply.url.join(child_text(response, "href")?).ok()?;
                let name = url.path_segments()?.next_back()?.to_string();
                let etag = response
                    .descendants()
                    .find(|node| node.has_tag_name((DAV, "getetag")))
                    .and_then(|etag| etag.text())
                    .map(str::trim)
                    .filter(|etag| !etag.is_empty())
                    .map(str::to_string);
                Some(Member { url, name, etag })
            })
            .collect();
        Ok(Some(members))
    }

    pub fn make_calendar(&self, url: &Url, name: &str, color: &str) -> Result<Created, DavError> {
        let method = Method::from_bytes(b"MKCALENDAR").expect("MKCALENDAR is a valid method");
        let mut reply = self.send(
            &method,
            url,
            &[(CONTENT_TYPE.as_str(), XML)],
            Some(&calendar_properties(name, Some(color))),
        )?;
        if reply.status.is_client_error()
            && !matches!(
                reply.status,
                StatusCode::METHOD_NOT_ALLOWED | StatusCode::CONFLICT | StatusCode::NOT_FOUND
            )
        {
            reply = self.send(
                &method,
                url,
                &[(CONTENT_TYPE.as_str(), XML)],
                Some(&calendar_properties(name, None)),
            )?;
        }
        match reply.status {
            status if status.is_success() => Ok(Created::New),
            StatusCode::METHOD_NOT_ALLOWED => Ok(Created::Exists),
            StatusCode::CONFLICT | StatusCode::NOT_FOUND => Ok(Created::ParentMissing),
            _ => Err(reply.failure(&method)),
        }
    }

    pub fn put(
        &self,
        url: &Url,
        body: &str,
        precondition: &Precondition,
    ) -> Result<Stored, DavError> {
        let mut headers = vec![(CONTENT_TYPE.as_str(), ICALENDAR)];
        match precondition {
            Precondition::Absent => headers.push(("If-None-Match", "*")),
            Precondition::Matches(Some(etag)) => headers.push(("If-Match", etag.as_str())),
            Precondition::Matches(None) => {}
        }
        let reply = self.send(&Method::PUT, url, &headers, Some(body))?;
        match reply.status {
            status if status.is_success() => Ok(Stored::Written(reply.etag)),
            StatusCode::PRECONDITION_FAILED => Ok(Stored::Conflict),
            status => Ok(Stored::Refused(format!(
                "PUT answered {status}: {}",
                reply.body.trim()
            ))),
        }
    }

    pub fn delete(&self, url: &Url) -> Result<(), DavError> {
        let reply = self.send(&Method::DELETE, url, &[], None)?;
        match reply.status {
            status if status.is_success() => Ok(()),
            StatusCode::NOT_FOUND => Ok(()),
            _ => Err(reply.failure(&Method::DELETE)),
        }
    }
}

pub fn as_collection(mut url: Url) -> Url {
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    url
}

fn parse(reply: &Reply) -> Result<Document<'_>, DavError> {
    Document::parse(&reply.body)
        .map_err(|error| DavError::Failed(format!("{} sent invalid XML: {error}", reply.url)))
}

fn child_text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|child| child.has_tag_name((DAV, name)))
        .and_then(|child| child.text())
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn calendar_properties(name: &str, color: Option<&str>) -> String {
    let color = color
        .map(|color| format!("<a:calendar-color>{color}</a:calendar-color>"))
        .unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:mkcalendar xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/"><d:set><d:prop><d:displayname>{}</d:displayname><c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>{color}</d:prop></d:set></c:mkcalendar>"#,
        escape_xml(name)
    )
}

fn escape_xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            _ => escaped.push(character),
        }
    }
    escaped
}
