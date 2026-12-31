-- 사람이 확인하고 정리한 파일. 기록은 남기고 파일만 없다. 같은 내용을 다시 넣으면 비운다.
ALTER TABLE blob ADD COLUMN removed_at INTEGER;

PRAGMA user_version = 9;
