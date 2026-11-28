-- 개발용 시드 데이터 (부록 N.2)
-- 주의: 운영 DB에는 적용하지 않습니다. migrations/ 밖에 보관하며 개발 DB에만 수동 적용합니다.

INSERT INTO users (user_id, email, display_name, password_hash) VALUES
 (1,'m1@test.local','팀원1','$argon2id$dev'),(2,'m2@test.local','팀원2','$argon2id$dev'),
 (3,'m3@test.local','팀원3','$argon2id$dev'),(4,'m4@test.local','팀원4','$argon2id$dev');

INSERT INTO teams (team_id, name, course_code, leader_user_id) VALUES
 (1,'테스트팀','DB-B2',1);

INSERT INTO team_settings (team_id, project_start, project_end) VALUES
 (1,'2026-11-28','2026-12-09');

INSERT INTO team_members (member_id, team_id, user_id, role, consent_at) VALUES
 (1,1,1,'LEADER',NOW()),(2,1,2,'MEMBER',NOW()),(3,1,3,'MEMBER',NOW()),(4,1,4,'MEMBER',NOW());

INSERT INTO data_sources (source_id, team_id, provider, external_ref, display_name) VALUES
 (1,1,'GOOGLE_DRIVE','test-folder-id','테스트 팀 폴더'),
 (2,1,'GITHUB','team/contrib-eval','메인 레포');

INSERT INTO git_daily_stats (source_id, member_id, stat_date, commits, lines_added, lines_deleted, prs, issues, reviews) VALUES
 (2,1,'2026-12-01',5,400,50,1,1,2),(2,1,'2026-12-03',4,300,40,1,0,1),(2,1,'2026-12-05',3,120,30,0,0,1),
 (2,2,'2026-12-02',3,200,20,1,0,1),(2,2,'2026-12-04',2,100,10,0,1,0),
 (2,3,'2026-12-03',2,150,15,0,0,0),
 (2,4,'2026-12-08',1,10,2,0,0,0);

INSERT INTO chat_message_stats (member_id, stat_date, provider, category_id, msg_count, char_count, reply_sec_sum, reply_count, mentioned_questions, unanswered) VALUES
 (1,'2026-11-28','KAKAO',1,30,1800,3000,10,0,0),(1,'2026-11-28','KAKAO',2,8,300,960,4,0,0),(1,'2026-11-28','KAKAO',5,20,200,0,0,0,0),
 (2,'2026-11-28','KAKAO',1,18,1000,4800,8,0,0),(2,'2026-11-29','DISCORD',4,12,500,2520,6,0,0),
 (3,'2026-11-29','KAKAO',1,10,500,4500,5,1,0),(3,'2026-11-29','KAKAO',5,25,250,0,0,0,0),
 (4,'2026-11-30','KAKAO',3,0,0,0,0,2,2),(4,'2026-11-30','KAKAO',5,6,40,0,0,0,0);

INSERT INTO drive_activities (source_id, member_id, actor_key, file_id, file_title, action, occurred_at) VALUES
 (1,1,'people/1','f1','중간보고서.docx','CREATE','2026-11-29 14:00:00'),(1,2,'people/2','f1','중간보고서.docx','EDIT','2026-11-30 10:00:00'),
 (1,2,'people/2','f2','ERD초안.drawio','CREATE','2026-12-01 11:00:00'),(1,2,'people/2','f2','ERD초안.drawio','COMMENT','2026-12-01 12:00:00'),
 (1,3,'people/3','f1','중간보고서.docx','EDIT','2026-12-02 15:00:00');

INSERT INTO peer_evaluations (team_id, evaluator_id, evaluatee_id, grade) VALUES
 (1,1,2,'A'),(1,1,3,'B'),(1,1,4,'C'),
 (1,2,1,'A'),(1,2,3,'B'),(1,2,4,'C'),
 (1,3,1,'A'),(1,3,2,'A'),(1,3,4,'C'),
 (1,4,1,'B'),(1,4,2,'B'),(1,4,3,'B');   -- 팀원4는 등급 1종류 → INVALID
