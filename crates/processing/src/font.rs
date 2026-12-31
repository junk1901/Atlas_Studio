//! 폰트 파일에 적힌 정보를 읽는다. 글자는 화면이 그린다.

use skrifa::{
    MetadataProvider,
    raw::{FontRef, TableProvider},
    string::StringId,
};
use studio_core::{AppError, ErrorCode, FontInfo, Result};

use crate::guard;

/// 유니코드에 있는 완성된 한글. 가부터 힣까지 11,172자다.
const HANGUL: std::ops::RangeInclusive<char> = '가'..='힣';
/// 이름과 라이선스 글이 이보다 길면 자른다. 전문은 파일에 그대로 있다.
const MAX_TEXT: usize = 2000;

pub fn read(bytes: &[u8]) -> Result<FontInfo> {
    guard(ErrorCode::DecoderPanic, || {
        let font = FontRef::new(bytes).map_err(broken)?;
        // 표의 목록은 앞에 있어, 뒤가 잘려도 열리기는 한다.
        let whole = |r: &skrifa::raw::TableRecord| {
            let end = u64::from(r.offset()) + u64::from(r.length());
            end <= bytes.len() as u64
        };
        if !font.table_directory().table_records().iter().all(whole) {
            return Err(ErrorCode::FileTruncated.into());
        }
        let glyphs = font.maxp().map_err(broken)?.num_glyphs();
        let chars = font.charmap();
        if glyphs == 0 || !chars.has_map() {
            return Err(broken("글자가 없습니다"));
        }
        let text = |id| {
            let found = font.localized_strings(id).english_or_first()?;
            let text: String = found.chars().take(MAX_TEXT).collect();
            Some(text.trim().to_owned()).filter(|t| !t.is_empty())
        };
        Ok(FontInfo {
            // 굵기가 여럿인 폰트는 앞의 이름에 묶음의 이름을, 뒤의 이름에 굵기까지 넣은 이름을 적는다.
            family: text(StringId::TYPOGRAPHIC_FAMILY_NAME).or_else(|| text(StringId::FAMILY_NAME)),
            style: text(StringId::TYPOGRAPHIC_SUBFAMILY_NAME)
                .or_else(|| text(StringId::SUBFAMILY_NAME)),
            glyphs: glyphs.into(),
            hangul: HANGUL.filter(|c| chars.map(*c).is_some()).count() as u32,
            variable: !font.axes().is_empty(),
            fs_type: font.os2().ok().map(|t| t.fs_type()),
            copyright: text(StringId::COPYRIGHT_NOTICE),
            license: text(StringId::LICENSE_DESCRIPTION),
            license_url: text(StringId::LICENSE_URL),
        })
    })
}

fn broken(why: impl ToString) -> AppError {
    AppError::new(ErrorCode::FormatUnsupported).with_detail(why)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Limits, probe, probe::needs_full_read};
    use studio_core::{MediaKind, SupportGrade};

    fn tiny() -> Vec<u8> {
        std::fs::read("../../tests/fixtures/font/tiny.ttf").unwrap()
    }

    /// 표 하나의 자리.
    fn table(font: &[u8], tag: &[u8]) -> usize {
        let at = font.windows(4).position(|w| w == tag).unwrap();
        u32::from_be_bytes(font[at + 8..at + 12].try_into().unwrap()) as usize
    }

    #[test]
    fn tc_m14_02_a_font_tells_its_name_letters_and_terms() {
        assert_eq!(
            read(&tiny()).unwrap(),
            FontInfo {
                family: Some("Tiny Test".into()),
                style: Some("Regular".into()),
                glyphs: 67,
                hangul: 3,
                variable: false,
                fs_type: Some(0),
                copyright: Some("Copyright 2026 The Tiny Test Project Authors".into()),
                license: Some(
                    "This Font Software is licensed under the SIL Open Font License, Version 1.1."
                        .into()
                ),
                license_url: Some("https://openfontlicense.org".into()),
            }
        );
    }

    #[test]
    fn tc_m14_02_the_embedding_bits_are_read_as_written() {
        for bits in [0_u16, 2, 4, 8, 0x0108] {
            let mut font = tiny();
            let at = table(&font, b"OS/2") + 8;
            font[at..at + 2].copy_from_slice(&bits.to_be_bytes());
            assert_eq!(read(&font).unwrap().fs_type, Some(bits));
        }
    }

    #[test]
    fn tc_m14_02_fonts_are_recognised_by_content_and_broken_ones_are_kept_only() {
        let font = tiny();
        assert!(needs_full_read(&font[..probe::HEADER_BYTES], "글꼴.ttf"));
        let p = probe(&font, "글꼴.ttf", &Limits::default());
        assert_eq!(
            (p.format.as_str(), p.kind, p.grade),
            ("ttf", MediaKind::Font, SupportGrade::Transform)
        );
        assert!(p.warnings.is_empty() && p.error.is_none());
        assert_eq!(p.meta["font"]["glyphs"], 67);

        let cut = probe(&font[..font.len() - 200], "글꼴.ttf", &Limits::default());
        assert_eq!(cut.error.unwrap().code, ErrorCode::FileTruncated);
        assert_eq!(
            (cut.kind, cut.grade),
            (MediaKind::Font, SupportGrade::Store)
        );
        for (head, name) in [(&b"OTTO"[..], "a.otf"), (b"\0\x01\0\0", "a.ttf")] {
            let p = probe(head, name, &Limits::default());
            assert_eq!(p.format, name[2..], "{name}");
            assert!(p.error.is_some());
        }
        // 묶음과 웹 폰트는 아직 보관만 한다.
        for (head, name) in [(&b"ttcf\0\x01"[..], "a.ttc"), (b"wOF2\0\x01", "a.woff2")] {
            let p = probe(head, name, &Limits::default());
            assert_eq!((p.format.as_str(), p.kind), (&name[2..], MediaKind::Font));
            assert_eq!(p.error.unwrap().code, ErrorCode::FormatUnsupported);
        }
    }
}
