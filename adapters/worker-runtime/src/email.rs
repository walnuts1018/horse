use mail_parser::{Address, HeaderName, MessageParser, decoders::html::html_to_text};

const MAX_DOCUMENT_BYTES: usize = 20 << 20;
const MAX_MIME_PARTS: usize = 256;

pub struct ParsedEmail {
    pub from: String,
    pub subject: String,
    pub date: String,
    pub body: String,
    pub has_attachments: bool,
}

pub fn parse_email(data: &[u8]) -> Result<ParsedEmail, &'static str> {
    if data.is_empty() || data.len() > MAX_DOCUMENT_BYTES {
        return Err("invalid_email_size");
    }
    let parser = MessageParser::new()
        .with_minimal_headers()
        .header_text(HeaderName::Subject);
    let Some(message) = parser.parse(data) else {
        if !data.contains(&b'\r')
            && !data.contains(&b'\n')
            && !data.contains(&b':')
            && let Ok(text) = std::str::from_utf8(data)
            && !text.trim().is_empty()
        {
            return Ok(ParsedEmail {
                from: String::new(),
                subject: String::new(),
                date: String::new(),
                body: text.trim().to_owned(),
                has_attachments: false,
            });
        }
        return Err("invalid_email");
    };
    if message.parts.len() > MAX_MIME_PARTS {
        return Err("email_too_many_parts");
    }

    let mut body_parts = Vec::new();
    let mut html_parts = Vec::new();
    let mut decoded_text_bytes = 0usize;
    for part in message.text_bodies() {
        if part.is_encoding_problem {
            return Err("invalid_email_encoding");
        }
        let text = part.text_contents().ok_or("invalid_email_encoding")?;
        decoded_text_bytes = decoded_text_bytes.saturating_add(text.len());
        if decoded_text_bytes > MAX_DOCUMENT_BYTES {
            return Err("email_text_too_large");
        }
        let text = text.trim();
        if !text.is_empty() {
            body_parts.push(text.to_owned());
        }
    }
    if body_parts.is_empty() {
        for part in message.html_bodies() {
            if part.is_encoding_problem {
                return Err("invalid_email_encoding");
            }
            let html = part.text_contents().ok_or("invalid_email_encoding")?;
            let text = html_to_text(html);
            decoded_text_bytes = decoded_text_bytes.saturating_add(text.len());
            if decoded_text_bytes > MAX_DOCUMENT_BYTES {
                return Err("email_text_too_large");
            }
            let text = text.trim();
            if !text.is_empty() {
                html_parts.push(text.to_owned());
            }
        }
    }

    let has_attachments = message.attachments().next().is_some();
    let body = if body_parts.is_empty() {
        html_parts.join("\n\n")
    } else {
        body_parts.join("\n\n")
    };
    if body.is_empty() && !has_attachments {
        return Err("email_has_no_readable_body");
    }
    let from = message
        .from()
        .and_then(Address::first)
        .and_then(|address| address.name())
        .unwrap_or_default()
        .to_owned();
    Ok(ParsedEmail {
        from,
        subject: message.subject().unwrap_or_default().to_owned(),
        date: message
            .date()
            .map(|date| date.to_rfc3339())
            .unwrap_or_default(),
        body,
        has_attachments,
    })
}
