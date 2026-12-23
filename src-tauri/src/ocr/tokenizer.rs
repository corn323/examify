use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Deserialize)]
pub struct TokenizerFile {
    pub model: TokenizerModel,
}

#[derive(Debug, Deserialize)]
pub struct TokenizerModel {
    pub vocab: HashMap<String, i64>,
}

fn bytes_to_unicode() -> HashMap<char, u8> {
    let mut char_to_byte: HashMap<char, u8> = HashMap::new();
    let mut byte_to_char_seen: Vec<bool> = vec![false; 256];
    let ranges: [(u32, u32); 3] = [(33, 126), (161, 172), (174, 255)];
    let mut byte_values: Vec<u8> = Vec::new();
    let mut char_values: Vec<u32> = Vec::new();
    for (start, end) in ranges {
        for value in start..=end {
            byte_values.push(value as u8);
            char_values.push(value);
        }
    }
    for value in &byte_values {
        byte_to_char_seen[*value as usize] = true;
    }
    let mut extra = 0u32;
    for value in 0..256u32 {
        if !byte_to_char_seen[value as usize] {
            byte_values.push(value as u8);
            char_values.push(256 + extra);
            extra += 1;
        }
    }
    for (byte, ch) in byte_values.iter().zip(char_values.iter()) {
        if let Some(ch) = char::from_u32(*ch) {
            char_to_byte.insert(ch, *byte);
        }
    }
    char_to_byte
}

pub struct LatexTokenizer {
    id_to_token: Vec<String>,
    char_to_byte: HashMap<char, u8>,
}

impl LatexTokenizer {
    pub fn new(file: TokenizerFile) -> Self {
        let max_id = file.model.vocab.values().copied().max().unwrap_or(0);
        let mut id_to_token = vec![String::new(); (max_id + 1).max(0) as usize];
        for (token, id) in &file.model.vocab {
            if *id >= 0 {
                id_to_token[*id as usize] = token.clone();
            }
        }
        Self {
            id_to_token,
            char_to_byte: bytes_to_unicode(),
        }
    }

    pub fn decode(&self, ids: &[i64]) -> String {
        let mut joined = String::new();
        for id in ids {
            if *id >= 0 {
                if let Some(token) = self.id_to_token.get(*id as usize) {
                    joined.push_str(token);
                }
            }
        }
        let mut bytes: Vec<u8> = Vec::new();
        for ch in joined.chars() {
            if let Some(byte) = self.char_to_byte.get(&ch) {
                bytes.push(*byte);
            }
        }
        let text = String::from_utf8_lossy(&bytes);
        text.replace(' ', "")
            .replace('?', " ")
            .replace("[EOS]", "")
            .replace("[BOS]", "")
            .replace("[PAD]", "")
            .trim()
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_byte_level_tokens() {
        let mut vocab = HashMap::new();
        vocab.insert("hello".to_string(), 0);
        vocab.insert("Ġworld".to_string(), 1);
        vocab.insert("[EOS]".to_string(), 2);
        let tokenizer = LatexTokenizer::new(TokenizerFile {
            model: TokenizerModel { vocab },
        });
        assert_eq!(tokenizer.decode(&[0, 1, 2]), "helloworld");
    }

    #[test]
    fn byte_mapping_roundtrips_printable_ascii() {
        let mapping = bytes_to_unicode();
        assert_eq!(mapping.get(&'A'), Some(&65));
        assert_eq!(mapping.get(&'!'), Some(&33));
    }

    #[test]
    fn decodes_byte_level_tokens_and_strips_special_tokens() {
        let mut vocab = HashMap::new();
        vocab.insert("[PAD]".to_string(), 0);
        vocab.insert("[BOS]".to_string(), 1);
        vocab.insert("[EOS]".to_string(), 2);
        vocab.insert("Ġ".to_string(), 3);
        vocab.insert("a".to_string(), 4);
        vocab.insert("b".to_string(), 5);
        vocab.insert("?".to_string(), 6);
        let tokenizer = LatexTokenizer::new(TokenizerFile {
            model: TokenizerModel { vocab },
        });
        assert_eq!(tokenizer.decode(&[4, 5]), "ab");
        assert_eq!(tokenizer.decode(&[1, 4, 3, 5, 2]), "ab");
        assert_eq!(tokenizer.decode(&[4, 6, 5]), "a b");
    }
}
