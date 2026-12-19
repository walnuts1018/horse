use std::{collections::HashMap, env, error::Error, fmt};

use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Generate},
};
use aws_config::{BehaviorVersion, meta::region::RegionProviderChain};
use aws_credential_types::Credentials;
use aws_sdk_s3::{Client, error::SdkError, operation::put_object::PutObjectError};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

const MAX_DOCUMENT_BYTES: usize = 20 << 20;
const EMAIL_V2_PREFIX: &str = "app-aesgcm-v2/";
const EMAIL_V1_PREFIX: &str = "app-aesgcm-v1/";

pub struct Document {
    pub mime_type: String,
    pub data: Vec<u8>,
}

pub struct ObjectStore {
    client: Client,
    bucket: String,
    email_keys: HashMap<String, Vec<u8>>,
    active_email_key_id: Option<String>,
}

struct EmailKeyring {
    keys: HashMap<String, Vec<u8>>,
    active_key_id: Option<String>,
}

#[derive(Debug)]
pub enum StoreError {
    /// 設定や入力が不正で、再試行しても成功しない。
    Invalid(&'static str),
    /// 外部ストレージや暗号処理が失敗した。原因を失わないよう元のエラーを保持する。
    Storage {
        operation: &'static str,
        source: Box<dyn Error + Send + Sync>,
    },
}

impl StoreError {
    fn storage(operation: &'static str, source: impl Error + Send + Sync + 'static) -> Self {
        Self::Storage {
            operation,
            source: Box::new(source),
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) => f.write_str(message),
            Self::Storage { operation, source } => write!(f, "{operation}: {source}"),
        }
    }
}

impl Error for StoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage { source, .. } => Some(source.as_ref()),
            Self::Invalid(_) => None,
        }
    }
}

impl ObjectStore {
    pub async fn from_env() -> Result<Self, Box<dyn Error + Send + Sync>> {
        let endpoint = required_env("S3_ENDPOINT")?;
        let url = reqwest::Url::parse(&endpoint)?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.username() != ""
            || url.password().is_some()
        {
            return Err(StoreError::Invalid("invalid S3 endpoint").into());
        }
        let bucket = required_env("S3_BUCKET")?;
        let access_key = env::var("S3_ACCESS_KEY_ID").unwrap_or_default();
        let secret_key = env::var("S3_SECRET_ACCESS_KEY").unwrap_or_default();
        if access_key.is_empty() != secret_key.is_empty() {
            return Err(StoreError::Invalid("incomplete S3 credentials").into());
        }
        let region = RegionProviderChain::default_provider().or_else("us-east-1");
        let config_builder = aws_config::defaults(BehaviorVersion::latest()).region(region);
        let config = if access_key.is_empty() {
            config_builder.load().await
        } else {
            config_builder
                .credentials_provider(Credentials::new(
                    access_key,
                    secret_key,
                    None,
                    None,
                    "horse-s3-static",
                ))
                .load()
                .await
        };
        let s3_config = aws_sdk_s3::config::Builder::from(&config)
            .endpoint_url(endpoint)
            .force_path_style(true)
            .build();
        let client = Client::from_conf(s3_config);
        let email_keyring =
            parse_email_keys(&env::var("EMAIL_BODY_ENCRYPTION_KEYS").unwrap_or_default())?;
        Ok(Self {
            client,
            bucket,
            email_keys: email_keyring.keys,
            active_email_key_id: email_keyring.active_key_id,
        })
    }

    pub async fn put(
        &self,
        household_id: Uuid,
        mime_type: &str,
        data: &[u8],
    ) -> Result<(String, String), StoreError> {
        if data.is_empty() || data.len() > MAX_DOCUMENT_BYTES {
            return Err(StoreError::Invalid("invalid document size"));
        }
        let hash = hex::encode(Sha256::digest(data));
        let (object_key, stored_data, checksum_kind, checksum) = if mime_type == "message/rfc822" {
            let key_id = self
                .active_email_key_id
                .as_deref()
                .ok_or(StoreError::Invalid("email encryption key is unavailable"))?;
            let key = self
                .email_keys
                .get(key_id)
                .ok_or(StoreError::Invalid("email encryption key is unavailable"))?;
            let fingerprint = email_fingerprint(key, data)?;
            let object_key = new_original_key(
                household_id,
                &format!("{EMAIL_V2_PREFIX}{key_id}/{fingerprint}"),
            );
            let stored_data = encrypt_email_body(key, &object_key, data)?;
            (object_key, stored_data, "hmac-sha256", fingerprint)
        } else {
            (
                new_original_key(household_id, &hash),
                data.to_vec(),
                "sha256",
                hash.clone(),
            )
        };
        let result = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(&object_key)
            .content_type(mime_type)
            .content_length(stored_data.len() as i64)
            .metadata(checksum_kind, checksum)
            .if_none_match("*")
            .body(aws_sdk_s3::primitives::ByteStream::from(stored_data))
            .send()
            .await;
        if let Err(put_error) = result {
            // SDKが応答を受け取れず再送すると、成功済みのキーへの条件付き作成が412になる。
            // 書き込みの成否を確定できない場合だけ、同じキーに同じ内容があるかを確認する。
            if put_result_may_be_unknown(&put_error)
                && self
                    .get(&object_key, mime_type)
                    .await
                    .is_ok_and(|existing| existing.data == data)
            {
                return Ok((object_key, hash));
            }
            tracing::warn!(
                error = %put_error,
                object_key = %object_key,
                "storing original document failed"
            );
            return Err(StoreError::storage(
                "store original document failed",
                put_error,
            ));
        }
        Ok((object_key, hash))
    }

    pub async fn delete(&self, object_key: &str) -> Result<(), StoreError> {
        if object_key.is_empty() {
            return Err(StoreError::Invalid("invalid original document key"));
        }
        self.client
            .delete_object()
            .bucket(&self.bucket)
            .key(object_key)
            .send()
            .await
            .map_err(|error| StoreError::storage("delete original document failed", error))?;
        Ok(())
    }

    pub async fn get(&self, object_key: &str, mime_type: &str) -> Result<Document, StoreError> {
        let object = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(object_key)
            .send()
            .await
            .map_err(|error| StoreError::storage("load original document failed", error))?;
        let encrypted = object_key.contains("/originals/app-aesgcm-v")
            || object_key.contains("/originals/sse-v1/");
        let max_stored = MAX_DOCUMENT_BYTES + if encrypted { 28 } else { 0 };
        let content_length = object.content_length().unwrap_or_default();
        if content_length <= 0 || content_length as usize > max_stored {
            return Err(StoreError::Invalid("invalid original document"));
        }
        let mut data = Vec::with_capacity(content_length as usize);
        let mut body = object.body;
        while let Some(chunk) = body.next().await {
            let chunk = chunk
                .map_err(|error| StoreError::storage("read original document failed", error))?;
            if data.len().saturating_add(chunk.len()) > max_stored {
                return Err(StoreError::Invalid("original document exceeds limit"));
            }
            data.extend_from_slice(&chunk);
        }
        if data.is_empty() {
            return Err(StoreError::Invalid("original document exceeds limit"));
        }
        // 原本以外のキー形式は検証できないため、素通しせず拒否する。
        let original_key = original_key(object_key)?;
        if let Some(suffix) = original_key.strip_prefix(EMAIL_V2_PREFIX) {
            let (key_id, fingerprint_path) = suffix
                .split_once('/')
                .ok_or(StoreError::Invalid("decrypt original document failed"))?;
            let key = self
                .email_keys
                .get(key_id)
                .ok_or(StoreError::Invalid("decrypt original document failed"))?;
            data = decrypt_email_body(key, object_key, &data)?;
            let expected = hex::decode(object_digest(fingerprint_path))
                .map_err(|_| StoreError::Invalid("original document fingerprint mismatch"))?;
            let mut fingerprint = email_fingerprint_mac(key)?;
            fingerprint.update(&data);
            fingerprint
                .verify_slice(&expected)
                .map_err(|_| StoreError::Invalid("original document fingerprint mismatch"))?;
        } else if let Some(hash_path) = original_key.strip_prefix(EMAIL_V1_PREFIX) {
            let mut decrypted = None;
            for key in self.email_keys.values() {
                if let Ok(plaintext) = decrypt_email_body(key, object_key, &data) {
                    decrypted = Some(plaintext);
                    break;
                }
            }
            data = decrypted.ok_or(StoreError::Invalid("decrypt original document failed"))?;
            verify_object_hash(hash_path, &data)?;
        } else if let Some(key) = original_key.strip_prefix("sse-v1/") {
            verify_object_hash(key, &data)?;
        } else {
            verify_object_hash(original_key, &data)?;
        }
        if data.is_empty() || data.len() > MAX_DOCUMENT_BYTES {
            return Err(StoreError::Invalid("invalid original document"));
        }
        Ok(Document {
            mime_type: mime_type.to_owned(),
            data,
        })
    }
}

fn put_result_may_be_unknown(error: &SdkError<PutObjectError>) -> bool {
    match error {
        SdkError::TimeoutError(_) | SdkError::ResponseError(_) => true,
        SdkError::DispatchFailure(error) => error.is_timeout() || error.is_io(),
        SdkError::ServiceError(error) => {
            let status = error.raw().status();
            status.as_u16() == 412 || status.is_server_error()
        }
        _ => false,
    }
}

fn original_key(object_key: &str) -> Result<&str, StoreError> {
    object_key
        .split_once("/originals/")
        .map(|(_, key)| key)
        .ok_or(StoreError::Invalid("invalid original document key"))
}

fn new_original_key(household_id: Uuid, digest_path: &str) -> String {
    // DB登録前のオブジェクトを複数のアップロードで共有すると、失敗した登録の後処理が別の登録に必要なオブジェクトを削除してしまう。
    format!("{household_id}/originals/{digest_path}/{}", Uuid::new_v4())
}

fn parse_email_keys(configuration: &str) -> Result<EmailKeyring, StoreError> {
    if configuration.is_empty() {
        return Ok(EmailKeyring {
            keys: HashMap::new(),
            active_key_id: None,
        });
    }
    let mut keys = HashMap::new();
    let mut active_key_id = None;
    for entry in configuration.split(',') {
        let (key_id, encoded_key) = entry
            .split_once(':')
            .ok_or(StoreError::Invalid("invalid email encryption keyring"))?;
        if !valid_key_id(key_id) || keys.contains_key(key_id) {
            return Err(StoreError::Invalid("invalid email encryption keyring"));
        }
        let key = STANDARD
            .decode(encoded_key)
            .map_err(|_| StoreError::Invalid("invalid email encryption keyring"))?;
        if key.len() != 32 {
            return Err(StoreError::Invalid("invalid email encryption keyring"));
        }
        if active_key_id.is_none() {
            active_key_id = Some(key_id.to_owned());
        }
        keys.insert(key_id.to_owned(), key);
    }
    Ok(EmailKeyring {
        keys,
        active_key_id,
    })
}

fn encrypt_email_body(
    key: &[u8],
    object_key: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>, StoreError> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| StoreError::Invalid("encrypt original document failed"))?;
    let nonce = Nonce::generate();
    let encrypted = cipher
        .encrypt(
            &nonce,
            aes_gcm::aead::Payload {
                msg: plaintext,
                aad: object_key.as_bytes(),
            },
        )
        .map_err(|_| StoreError::Invalid("encrypt original document failed"))?;
    let mut output = Vec::with_capacity(nonce.len() + encrypted.len());
    output.extend_from_slice(&nonce);
    output.extend_from_slice(&encrypted);
    Ok(output)
}

fn email_fingerprint_mac(key: &[u8]) -> Result<Hmac<Sha256>, StoreError> {
    let mut derivation = <Hmac<Sha256> as hmac::digest::KeyInit>::new_from_slice(key)
        .map_err(|_| StoreError::Invalid("fingerprint original document failed"))?;
    derivation.update(b"horse/email-object-fingerprint-key/v1");
    let derived = derivation.finalize().into_bytes();
    <Hmac<Sha256> as hmac::digest::KeyInit>::new_from_slice(&derived)
        .map_err(|_| StoreError::Invalid("fingerprint original document failed"))
}

fn email_fingerprint(key: &[u8], plaintext: &[u8]) -> Result<String, StoreError> {
    let mut fingerprint = email_fingerprint_mac(key)?;
    fingerprint.update(plaintext);
    Ok(hex::encode(fingerprint.finalize().into_bytes()))
}

fn valid_key_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn decrypt_email_body(
    key: &[u8],
    object_key: &str,
    ciphertext: &[u8],
) -> Result<Vec<u8>, StoreError> {
    if ciphertext.len() < 28 {
        return Err(StoreError::Invalid("encrypted email body is truncated"));
    }
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| StoreError::Invalid("decrypt original document failed"))?;
    let nonce = Nonce::try_from(&ciphertext[..12])
        .map_err(|_| StoreError::Invalid("decrypt original document failed"))?;
    cipher
        .decrypt(
            &nonce,
            aes_gcm::aead::Payload {
                msg: &ciphertext[12..],
                aad: object_key.as_bytes(),
            },
        )
        .map_err(|_| StoreError::Invalid("decrypt original document failed"))
}

fn verify_object_hash(object_key: &str, data: &[u8]) -> Result<(), StoreError> {
    let expected = hex::decode(object_digest(object_key))
        .map_err(|_| StoreError::Invalid("invalid object digest format"))?;
    if expected.len() != 32 {
        return Err(StoreError::Invalid("invalid object digest format"));
    }
    let actual = Sha256::digest(data);
    if actual.as_slice().ct_eq(&expected).unwrap_u8() != 1 {
        return Err(StoreError::Invalid("original document hash mismatch"));
    }
    Ok(())
}

fn object_digest(path: &str) -> &str {
    path.split_once('/').map_or(path, |(digest, _)| digest)
}

fn required_env(name: &str) -> Result<String, Box<dyn Error + Send + Sync>> {
    let value = std::env::var(name)?;
    if value.trim().is_empty() {
        return Err(StoreError::Invalid("required worker configuration is empty").into());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_uploads_have_separate_keys_with_compatible_checksums() {
        let household = Uuid::nil();
        let data = b"document";
        let hash = hex::encode(Sha256::digest(data));
        let old_key = format!("{household}/originals/{hash}");
        let first = new_original_key(household, &hash);
        let second = new_original_key(household, &hash);
        assert_ne!(first, second);
        for key in [old_key, first, second] {
            let path = original_key(&key).unwrap();
            assert!(verify_object_hash(path, data).is_ok());
            assert!(verify_object_hash(path, b"other document").is_err());
        }
    }

    #[test]
    fn object_hash_verification_rejects_malformed_digests() {
        let data = b"document";
        let hash = hex::encode(Sha256::digest(data));
        assert!(verify_object_hash(&hash, data).is_ok());
        // 長さの違うダイジェストを検証なしで受け入れると改ざんを検知できない。
        assert!(verify_object_hash("abc", data).is_err());
        assert!(verify_object_hash(&format!("{hash}00"), data).is_err());
        assert!(verify_object_hash(&"z".repeat(64), data).is_err());
    }

    #[tokio::test]
    async fn put_recovers_only_the_matching_object_after_an_ambiguous_retry() {
        use aws_sdk_s3::config::{Region, retry::RetryConfig};
        use std::time::Duration;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::{TcpListener, TcpStream},
        };

        async fn read_request(connection: &mut TcpStream) -> String {
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(connection.read_u8().await.unwrap());
            }
            let headers = String::from_utf8(request).unwrap();
            if headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("expect: 100-continue"))
            {
                connection
                    .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
                    .await
                    .unwrap();
            }
            let body_size = headers
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            let mut body = vec![0; body_size];
            connection.read_exact(&mut body).await.unwrap();
            headers.lines().next().unwrap().to_owned()
        }

        async fn response(connection: &mut TcpStream, status: &str, data: &[u8]) {
            connection
                .write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            connection.write_all(data).await.unwrap();
        }

        for original in [Some(b"memo".as_slice()), Some(b"fake".as_slice()), None] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                let (mut first, _) = listener.accept().await.unwrap();
                let put = read_request(&mut first).await;
                let path = put
                    .strip_prefix("PUT ")
                    .and_then(|line| line.strip_suffix(" HTTP/1.1"))
                    .unwrap()
                    .split('?')
                    .next()
                    .unwrap();
                if let Some(original) = original {
                    // 最初の書き込みは反映済みだが成功応答は失われ、再送は412になる。
                    response(
                        &mut first,
                        "500 Internal Server Error",
                        b"<Error><Code>InternalError</Code></Error>",
                    )
                    .await;
                    drop(first);
                    let (mut retry, _) = listener.accept().await.unwrap();
                    assert_eq!(read_request(&mut retry).await, put);
                    response(
                        &mut retry,
                        "412 Precondition Failed",
                        b"<Error><Code>PreconditionFailed</Code></Error>",
                    )
                    .await;
                    drop(retry);
                    let (mut read, _) = listener.accept().await.unwrap();
                    let get = read_request(&mut read).await;
                    let get_path = get
                        .strip_prefix("GET ")
                        .and_then(|line| line.strip_suffix(" HTTP/1.1"))
                        .unwrap()
                        .split('?')
                        .next()
                        .unwrap();
                    assert_eq!(get_path, path);
                    response(&mut read, "200 OK", original).await;
                } else {
                    response(
                        &mut first,
                        "403 Forbidden",
                        b"<Error><Code>AccessDenied</Code></Error>",
                    )
                    .await;
                    drop(first);
                    assert!(
                        tokio::time::timeout(Duration::from_millis(100), listener.accept())
                            .await
                            .is_err()
                    );
                }
            });
            let config = aws_sdk_s3::Config::builder()
                .behavior_version(BehaviorVersion::latest())
                .region(Region::new("us-east-1"))
                .credentials_provider(Credentials::new("test", "test", None, None, "local"))
                .endpoint_url(endpoint)
                .force_path_style(true)
                .retry_config(RetryConfig::standard().with_max_attempts(2))
                .build();
            let store = ObjectStore {
                client: Client::from_conf(config),
                bucket: "horse".to_owned(),
                email_keys: HashMap::new(),
                active_email_key_id: None,
            };
            let result = tokio::time::timeout(
                Duration::from_secs(10),
                store.put(Uuid::new_v4(), "text/plain", b"memo"),
            )
            .await
            .unwrap();
            if original == Some(b"memo".as_slice()) {
                let (_, checksum) = result.unwrap();
                assert_eq!(checksum, hex::encode(Sha256::digest(b"memo")));
            } else {
                let error = result.unwrap_err();
                let sdk_error = error
                    .source()
                    .unwrap()
                    .downcast_ref::<SdkError<PutObjectError>>()
                    .unwrap();
                let expected = if original.is_some() { 412 } else { 403 };
                assert_eq!(
                    sdk_error.raw_response().unwrap().status().as_u16(),
                    expected
                );
            }
            tokio::time::timeout(Duration::from_secs(10), server)
                .await
                .unwrap()
                .unwrap();
        }
    }

    #[test]
    fn storage_errors_keep_the_underlying_reason() {
        let error = StoreError::storage(
            "load original document failed",
            std::io::Error::other("connection refused"),
        );
        assert!(error.to_string().contains("connection refused"));
        assert!(error.source().is_some());
        assert!(StoreError::Invalid("invalid key").source().is_none());
    }

    #[test]
    fn only_original_object_keys_are_accepted() {
        assert_eq!(
            original_key("household/originals/abc/def").unwrap(),
            "abc/def"
        );
        assert!(original_key("household/other/abc").is_err());
    }
}
