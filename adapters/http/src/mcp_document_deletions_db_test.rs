use diesel_async::SimpleAsyncConnection;

use super::*;

#[tokio::test]
async fn deleting_evidence_requires_the_unchanged_preview_and_respects_web_constraints() {
    let postgres = horse_test_infra::TestPostgres::start().await.unwrap();
    horse_test_infra::apply_migrations(postgres.connection_url()).unwrap();
    let pool = horse_postgres_common::connect(postgres.connection_url())
        .await
        .unwrap();
    let mut conn = pool.get().await.unwrap();
    conn.batch_execute(
        "INSERT INTO households (id, name) VALUES
           ('00000000-0000-0000-0000-000000000001', 'Home'),
           ('00000000-0000-0000-0000-000000000002', 'Other');
         INSERT INTO members (id, oidc_subject, display_name) VALUES
           ('00000000-0000-0000-0000-000000000011', 'author', 'Author'),
           ('00000000-0000-0000-0000-000000000012', 'reader', 'Reader');
         INSERT INTO household_members (household_id, member_id, role) VALUES
           ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000011', 'OWNER'),
           ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000012', 'MEMBER'),
           ('00000000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000011', 'OWNER');
         INSERT INTO source_documents
           (id, household_id, sha256, object_key, mime_type, source_kind, original_filename, created_by)
         VALUES
           ('00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000001', repeat('a', 64),
            'one', 'image/png', 'receipt', 'receipt.png', '00000000-0000-0000-0000-000000000011'),
           ('00000000-0000-0000-0000-000000000022', '00000000-0000-0000-0000-000000000001', repeat('b', 64),
            'two', 'image/png', 'receipt', 'receipt.png', '00000000-0000-0000-0000-000000000011'),
           ('00000000-0000-0000-0000-000000000023', '00000000-0000-0000-0000-000000000001', repeat('c', 64),
            'three', 'image/png', 'receipt', 'child.png', '00000000-0000-0000-0000-000000000011');
         INSERT INTO source_document_attachments
            (household_id, parent_document_id, child_document_id, attachment_index, filename, mime_type)
         VALUES
           ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000022',
            '00000000-0000-0000-0000-000000000023', 0, 'child.png', 'image/png');
         UPDATE source_documents SET metadata = jsonb_build_object('evidenceTitle', 'March receipt')
         WHERE id = '00000000-0000-0000-0000-000000000021';
         INSERT INTO source_observations
           (id, household_id, source_document_id, source_hash, source_kind, transaction_kind)
         VALUES
           ('00000000-0000-0000-0000-000000000041', '00000000-0000-0000-0000-000000000001',
            '00000000-0000-0000-0000-000000000021', repeat('d', 64), 'receipt', 'purchase');",
    )
    .await
    .unwrap();

    let household_id = Uuid::from_u128(1);
    let author = || Actor {
        member_id: Uuid::from_u128(0x11),
        subject: "author",
    };
    let reader = || Actor {
        member_id: Uuid::from_u128(0x12),
        subject: "reader",
    };
    let document_id = Uuid::from_u128(0x21);
    let attachment = Uuid::from_u128(0x23);
    let target = |household, id| DocumentRef {
        household_id: Some(household),
        document_id: id,
    };
    let digest = "11".repeat(32);
    assert!(matches!(
        document_deletions::preview(
            &pool,
            author(),
            target(Uuid::from_u128(2), document_id),
            &digest,
        )
        .await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        document_deletions::preview(&pool, author(), target(household_id, attachment), &digest,)
            .await,
        Err(Error::Blocked(Blocked::Attachment))
    ));
    assert!(matches!(
        document_deletions::delete_web(&pool, author(), attachment).await,
        Err(Error::Blocked(Blocked::Attachment))
    ));
    let original =
        document_deletions::preview(&pool, author(), target(household_id, document_id), &digest)
            .await
            .unwrap();
    assert_eq!(original.filename, "receipt.png");
    assert_eq!(original.household_name, "Home");
    assert_eq!(original.display_name, "March receipt");
    assert_eq!(original.observation_count, 1);
    assert_eq!(original.observation_history_count, 0);
    assert!(!original.has_memo);

    let approval = || Approval {
        preview_digest: &digest,
        summary: &original.summary,
    };
    conn.batch_execute(
        "INSERT INTO source_document_attachments
           (household_id, parent_document_id, child_document_id, attachment_index, filename, mime_type)
         VALUES
           ('00000000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000021',
            '00000000-0000-0000-0000-000000000022', 0, 'receipt.png', 'image/png');",
    )
    .await
    .unwrap();
    assert!(matches!(
        document_deletions::delete_approved(&pool, author(), household_id, document_id, approval())
            .await,
        Err(Error::Blocked(Blocked::Attachment))
    ));
    conn.batch_execute(
        "DELETE FROM source_document_attachments
         WHERE parent_document_id = '00000000-0000-0000-0000-000000000021';",
    )
    .await
    .unwrap();
    assert!(matches!(
        document_deletions::delete_approved(
            &pool,
            reader(),
            household_id,
            document_id,
            approval(),
        )
        .await,
        Err(Error::StalePreview)
    ));
    assert!(matches!(
        document_deletions::delete_approved(
            &pool,
            author(),
            household_id,
            document_id,
            Approval {
                preview_digest: &digest,
                summary: "A different summary",
            },
        )
        .await,
        Err(Error::StalePreview)
    ));
    conn.batch_execute(
        "UPDATE source_documents SET metadata = jsonb_build_object('label', 'Updated')
         WHERE id = '00000000-0000-0000-0000-000000000021';",
    )
    .await
    .unwrap();
    assert!(matches!(
        document_deletions::delete_approved(
            &pool,
            author(),
            household_id,
            document_id,
            approval(),
        )
        .await,
        Err(Error::StalePreview)
    ));
    let before_ignore_digest = "33".repeat(32);
    let before_ignore = document_deletions::preview(
        &pool,
        author(),
        target(household_id, document_id),
        &before_ignore_digest,
    )
    .await
    .unwrap();
    conn.batch_execute(
        "INSERT INTO source_observation_actions
           (id, household_id, document_id, observation_id, actor_id, action, reason)
         VALUES
           ('00000000-0000-0000-0000-000000000051', '00000000-0000-0000-0000-000000000001',
            '00000000-0000-0000-0000-000000000021', '00000000-0000-0000-0000-000000000041',
            '00000000-0000-0000-0000-000000000012', 'ignore', 'Ignore duplicate statement line');",
    )
    .await
    .unwrap();
    assert!(matches!(
        document_deletions::delete_approved(
            &pool,
            author(),
            household_id,
            document_id,
            Approval {
                preview_digest: &before_ignore_digest,
                summary: &before_ignore.summary,
            },
        )
        .await,
        Err(Error::StalePreview)
    ));
    let before_reason_digest = "44".repeat(32);
    let before_reason = document_deletions::preview(
        &pool,
        author(),
        target(household_id, document_id),
        &before_reason_digest,
    )
    .await
    .unwrap();
    assert_eq!(before_reason.observation_history_count, 1);
    conn.batch_execute(
        "UPDATE source_observation_actions SET reason = 'Corrected reason'
         WHERE id = '00000000-0000-0000-0000-000000000051';",
    )
    .await
    .unwrap();
    assert!(matches!(
        document_deletions::delete_approved(
            &pool,
            author(),
            household_id,
            document_id,
            Approval {
                preview_digest: &before_reason_digest,
                summary: &before_reason.summary,
            },
        )
        .await,
        Err(Error::StalePreview)
    ));
    let fresh_digest = "22".repeat(32);
    let fresh = document_deletions::preview(
        &pool,
        reader(),
        target(household_id, document_id),
        &fresh_digest,
    )
    .await
    .unwrap();
    let execute = || {
        document_deletions::delete_approved(
            &pool,
            reader(),
            household_id,
            document_id,
            Approval {
                preview_digest: &fresh_digest,
                summary: &fresh.summary,
            },
        )
    };
    let (first, second) = tokio::join!(execute(), execute());
    match (first, second) {
        (Ok(deleted), Err(Error::NotFound)) | (Err(Error::NotFound), Ok(deleted)) => {
            assert_eq!(deleted.object_key, "one");
        }
        _ => panic!("exactly one approved deletion must succeed"),
    }
    drop(conn);
    postgres.terminate().await.unwrap();
}
