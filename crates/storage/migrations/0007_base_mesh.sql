-- 다른 모델의 출발점으로 쓰려고 등록한 모델. 버전은 리비전이고, 권리는 에셋의 것을 쓴다. 뼈대의 종류와 위상 ID는
-- 파일 내용에서 정해지므로 media_meta에 있다.
CREATE TABLE base_mesh (
  asset_id TEXT PRIMARY KEY REFERENCES asset(id),
  kind TEXT NOT NULL CHECK (kind IN ('body','head','hand','animal','object','garment','hair','equipment')),
  created_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

PRAGMA user_version = 7;
