use choscordb_driver_api::{Result, lowercase_hex};
use choscordb_nosql::error::invalid;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

pub(crate) struct Credentials<'a> {
    pub(crate) id: &'a str,
    pub(crate) secret: &'a str,
    pub(crate) session: Option<&'a str>,
}

pub(crate) struct Signed {
    pub(crate) date: String,
    pub(crate) authorization: String,
}

pub(crate) struct Request<'a> {
    pub(crate) host: &'a str,
    pub(crate) region: &'a str,
    pub(crate) target: &'a str,
    pub(crate) content_type: &'a str,
    pub(crate) body: &'a [u8],
}

fn hash(data: &[u8]) -> String {
    lowercase_hex(&Sha256::digest(data))
}

fn mac(key: &[u8], data: &str) -> Result<Vec<u8>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .map_err(|_| invalid("The secret access key is not valid."))?;
    mac.update(data.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

pub(crate) fn sign(
    request: &Request<'_>,
    credentials: &Credentials<'_>,
    now: OffsetDateTime,
) -> Result<Signed> {
    let day = format!(
        "{:04}{:02}{:02}",
        now.year(),
        u8::from(now.month()),
        now.day()
    );
    let date = format!(
        "{day}T{:02}{:02}{:02}Z",
        now.hour(),
        now.minute(),
        now.second()
    );
    let mut headers = vec![
        ("content-type", request.content_type),
        ("host", request.host),
        ("x-amz-date", date.as_str()),
    ];
    if let Some(session) = credentials.session {
        headers.push(("x-amz-security-token", session));
    }
    headers.push(("x-amz-target", request.target));
    let names: Vec<_> = headers.iter().map(|(name, _)| *name).collect();
    let names = names.join(";");
    let written: String = headers
        .iter()
        .map(|(name, value)| format!("{name}:{}\n", value.trim()))
        .collect();
    let canonical = format!("POST\n/\n\n{written}\n{names}\n{}", hash(request.body));
    let scope = format!("{day}/{}/dynamodb/aws4_request", request.region);
    let text = format!(
        "AWS4-HMAC-SHA256\n{date}\n{scope}\n{}",
        hash(canonical.as_bytes())
    );
    let first = format!("AWS4{}", credentials.secret);
    let key = [day.as_str(), request.region, "dynamodb", "aws4_request"]
        .iter()
        .try_fold(first.into_bytes(), |key, part| mac(&key, part))?;
    Ok(Signed {
        authorization: format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={names}, Signature={}",
            credentials.id,
            lowercase_hex(&mac(&key, &text)?)
        ),
        date,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_equals_the_one_of_the_amazon_library() {
        let request = Request {
            host: "dynamodb.eu-west-1.amazonaws.com",
            region: "eu-west-1",
            target: "DynamoDB_20120810.ListTables",
            content_type: "application/x-amz-json-1.0",
            body: b"{\"Limit\":1}",
        };
        let now = OffsetDateTime::from_unix_timestamp(1_709_175_845).unwrap();
        for (session, expected) in [
            (
                None,
                "0743e3cf03f6dc08f3326ca3e266946f505e936ad0a9684feafe384c104ecd56",
            ),
            (
                Some("session/token+x=="),
                "93b87be41fb81f89ffdd4cbaac1fe6f16fa6911e9049c4ac7bcb12ee4462c8c4",
            ),
        ] {
            let credentials = Credentials {
                id: "AKIDEXAMPLE",
                secret: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
                session,
            };
            let signed = sign(&request, &credentials, now).unwrap();
            assert_eq!(signed.date, "20240229T030405Z");
            let signature = signed.authorization.rsplit('=').next();
            assert_eq!(signature, Some(expected));
        }
    }
}
