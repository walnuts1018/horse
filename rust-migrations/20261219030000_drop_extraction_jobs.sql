-- 抽出ワーカーを廃止し、観測は抽出ジョブを介さずに保存されるようになった。
-- extraction_job_id を参照する外部キーと一意制約を残したままではジョブテーブルを削除できないため、列ごと依存オブジェクトを外す。
ALTER TABLE source_observations DROP COLUMN extraction_job_id CASCADE;

DROP TABLE extraction_jobs;
