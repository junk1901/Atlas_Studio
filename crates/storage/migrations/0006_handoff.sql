-- 웹 서비스에 올리려고 내보낸 그림. 묶음을 나중에 고쳐도 그때 올린 그림이 남는다.
CREATE TABLE handoff (
  id TEXT PRIMARY KEY, set_id TEXT NOT NULL REFERENCES reference_set(id),
  views_json TEXT NOT NULL CHECK (json_valid(views_json)),   -- 올리는 순서대로 방위각과 리비전
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX handoff_set_ix ON handoff(set_id, id);

-- 그 그림으로 서비스에서 만들어 받은 에셋. 서비스와 모델 버전은 asset_source에, 약관은 asset_license에 있다.
CREATE TABLE handoff_result (
  asset_id TEXT PRIMARY KEY REFERENCES asset(id),
  handoff_id TEXT NOT NULL REFERENCES handoff(id),
  plan TEXT NOT NULL CHECK (plan IN ('paid_private','paid_public','free')),
  made_on TEXT NOT NULL CHECK (made_on IS date(made_on))     -- 서비스에서 만든 날
) STRICT, WITHOUT ROWID;

PRAGMA user_version = 6;
