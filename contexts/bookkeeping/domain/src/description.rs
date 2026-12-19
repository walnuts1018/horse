use std::fmt;

/// 仕訳の説明文として保存できる文字列。
/// 文字数で上限を判定する。バイト長で判定すると、日本語のように1文字が複数バイトになる説明文だけが不当に短く制限されるため。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Description(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DescriptionError;

impl Description {
    pub const MAX_CHARS: usize = 240;

    pub fn parse(value: impl Into<String>) -> Result<Self, DescriptionError> {
        let value = value.into();
        if value.chars().count() > Self::MAX_CHARS {
            return Err(DescriptionError);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for Description {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::Description;

    #[test]
    fn counts_characters_instead_of_utf8_bytes() {
        let japanese = "あ".repeat(100);
        assert!(japanese.len() > Description::MAX_CHARS);
        assert_eq!(
            Description::parse(japanese.clone()).unwrap().as_str(),
            japanese
        );
        assert!(Description::parse("あ".repeat(Description::MAX_CHARS + 1)).is_err());
    }
}
