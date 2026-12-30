-- 이름을 붙여 저장한 작업 순서. 결과마다 만든 방법을 따로 남기므로 고치기 전의 순서는 두지 않는다.
CREATE TABLE workflow (
  id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE,
  graph_json TEXT NOT NULL CHECK (json_valid(graph_json)),
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
) STRICT;

PRAGMA user_version = 8;
