use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// DB에 저장하는 문자열과 1:1로 대응하는 열거형을 만든다.
macro_rules! str_enum {
    ($(#[$doc:meta])* $name:ident { $($(#[$attr:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
        #[ts(export)]
        pub enum $name {
            $($(#[$attr])* #[serde(rename = $text)] $variant,)+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text,)+ }
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::AppError;
            fn from_str(s: &str) -> crate::Result<Self> {
                match s {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(crate::AppError::new(crate::ErrorCode::InvalidInput)
                        .with_detail(format!("{}: {s}", stringify!($name)))),
                }
            }
        }
    };
}

pub(crate) use str_enum;

str_enum!(Category {
    Character = "character", Prop = "prop", Building = "building",
    Background = "background", Tile = "tile", Ui = "ui",
    Vfx = "vfx", Audio = "audio", Font = "font", Palette = "palette", Reference = "reference",
    BaseMesh = "base_mesh", Other = "other",
});
str_enum!(
    /// 에셋을 얻은 방법.
    SourceOrigin {
        SelfMade = "self_made", Store = "store", Editor = "editor",
        AiGenerated = "ai_generated", Derived = "derived", Unknown = "unknown",
    }
);
str_enum!(
    /// 유료 생성 서비스.
    Service { RetroDiffusion = "retro_diffusion", PixelLab = "pixellab" }
);
str_enum!(
    /// 웹 서비스에서 만들 때의 요금제와 공개 여부. 상업용으로 써도 되는지가 여기에 달려 있다.
    ServicePlan { PaidPrivate = "paid_private", PaidPublic = "paid_public", Free = "free" }
);
str_enum!(
    /// 유료 요청 하나의 상태. `unknown`이면 사람이 확인하기 전에 다시 보내지 않는다.
    PaidState {
        Approved = "approved", Submitting = "submitting", Unknown = "unknown",
        Running = "running", Succeeded = "succeeded", Failed = "failed",
    }
);
str_enum!(
    /// 영상의 한 장을 쓸 수 있는지.
    TurnVerdict {
        Good = "good", Duplicate = "duplicate", Blurred = "blurred", Distorted = "distorted",
    }
);
str_enum!(
    /// 기본 모델의 종류. `Body`만 사람의 키, 선 자세, 뼈대를 검사한다.
    BaseKind {
        Body = "body", Head = "head", Hand = "hand", Animal = "animal", Object = "object",
        Garment = "garment", Hair = "hair", Equipment = "equipment",
    }
);
str_enum!(
    /// 뼈 이름으로 알아본 뼈대. `Other`는 뼈는 있지만 모르는 이름이다.
    Skeleton { Vrm = "vrm", Mixamo = "mixamo", Other = "other" }
);
str_enum!(RightsState {
    Unknown = "unknown", ReviewRequired = "review_required",
    Cleared = "cleared", Restricted = "restricted",
});
str_enum!(RevisionOrigin {
    Original = "original", Derived = "derived", ExternalEdit = "external_edit",
});
str_enum!(RevisionState {
    Draft = "draft", InReview = "in_review", Approved = "approved",
    Rejected = "rejected", Superseded = "superseded",
});
str_enum!(
    /// 앱이 부를 수 있는 외부 프로그램.
    ToolKind { Aseprite = "aseprite", Ffmpeg = "ffmpeg", Blender = "blender", Effekseer = "effekseer" }
);
str_enum!(JobKind {
    Import = "import", Pipeline = "pipeline", Export = "export", Maintenance = "maintenance",
    Generate = "generate",
});
str_enum!(JobState {
    Queued = "queued", Running = "running", AwaitingReview = "awaiting_review",
    Succeeded = "succeeded", Failed = "failed", Cancelled = "cancelled",
    Interrupted = "interrupted",
});
str_enum!(NodeState {
    Pending = "pending", Running = "running", AwaitingReview = "awaiting_review",
    Succeeded = "succeeded", Failed = "failed", Cancelled = "cancelled", Skipped = "skipped",
});
str_enum!(
    /// 구간을 되풀이하는 차례. 이름은 Aseprite가 쓰는 그대로다.
    #[derive(Default)]
    TagDirection {
        #[default] Forward = "forward", Reverse = "reverse",
        PingPong = "pingpong", PingPongReverse = "pingpong_reverse",
    }
);
str_enum!(Severity { Error = "error", Warn = "warn", Info = "info" });
str_enum!(Decision { Approved = "approved", Rejected = "rejected", Revoked = "revoked" });
str_enum!(
    /// 라이선스 조건. 모르면 `Unknown`이며 허용으로 해석하지 않는다.
    Permission { Yes = "yes", No = "no", Unknown = "unknown" }
);
str_enum!(MediaKind {
    Image = "image", Sheet = "sheet", Model = "model", Audio = "audio", Video = "video",
    Font = "font", Palette = "palette", Document = "document", Other = "other",
});
str_enum!(
    /// 파일을 어디까지 다룰 수 있는지. 보관 → 미리보기 → 변환 순으로 넓어진다.
    SupportGrade { Store = "store", Preview = "preview", Transform = "transform" }
);
str_enum!(ImportOutcome {
    Imported = "imported", StoredOnly = "stored_only",
    Duplicate = "duplicate", Rejected = "rejected",
});
str_enum!(
    /// `binary`는 투명·불투명 두 단계로, `keep`은 임계값 이상의 투명도를 그대로 둔다.
    AlphaMode { Binary = "binary", Keep = "keep" }
);
str_enum!(
    /// 반투명한 곳의 색을 적는 방식. `premultiplied`는 색에 투명도를 미리 곱해 둔 것이라, 그대로 쓰면 가장자리가
    /// 어둡다. 앱은 언제나 `straight`로 보관한다.
    PictureAlpha { Straight = "straight", Premultiplied = "premultiplied" }
);
str_enum!(
    /// 게임 화면에 겹치는 방법. `add`는 뒤의 색에 더해 빛나게 하고, 검은색은 보이지 않는다.
    BlendMode { Normal = "normal", Add = "add" }
);
str_enum!(
    /// 상업용은 모든 입력의 권리가 확인되어야 내보낼 수 있다.
    ExportUsage { Commercial = "commercial", NonCommercial = "non_commercial" }
);
str_enum!(
    /// 내보낸 것을 쓸 곳. `godot`은 그림마다 바로 쓰는 장면을, `unity`와 `unreal`은 모델마다 그 엔진의 방식으로
    /// 나눈 텍스처를 함께 준다.
    #[derive(Default)]
    ExportEngine { #[default] Generic = "generic", Godot = "godot", Unity = "unity", Unreal = "unreal" }
);
str_enum!(
    /// 타일로 맵을 그릴 곳. `engine`이면 게임 엔진 안에서 그리므로 엔진의 파일만 준다.
    #[derive(Default)]
    MapEditor { #[default] Engine = "engine", Tiled = "tiled", Ldtk = "ldtk" }
);
str_enum!(MapLayerKind { Tiles = "tiles", Objects = "objects", Image = "image" });
str_enum!(
    /// 노드 포트의 종류. 서로 다른 종류는 이을 수 없다.
    PortType {
        Image = "image", ImageSeq = "image_seq", Mask = "mask", Palette = "palette",
        RefSet = "ref_set", GeometryMap = "geometry_map", Video = "video", Model = "model",
        TextureSet = "texture_set", Sheet = "sheet", Audio = "audio", Report = "report",
    }
);
str_enum!(VerticalAlign { Center = "center", Bottom = "bottom" });

#[cfg(test)]
mod tests {
    use super::*;

    /// DB의 CHECK 제약, serde 이름, `as_str`이 서로 어긋나지 않는지 본다.
    #[test]
    fn enum_text_round_trips() {
        for s in JobState::ALL {
            assert_eq!(serde_json::to_value(s).unwrap(), s.as_str());
            assert_eq!(s.as_str().parse::<JobState>().unwrap(), *s);
        }
        assert!("Running".parse::<JobState>().is_err());
    }

    #[test]
    fn ids_sort_by_creation() {
        let ids: Vec<_> = (0..100).map(|_| crate::new_id()).collect();
        assert!(ids.is_sorted());
        assert_eq!(ids[0].len(), 36);
    }
}
