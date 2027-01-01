 AND EXISTS(SELECT 1 FROM selected_collection
     WHERE b.kind='automatic' AND item.input_ref->>'collectionRunRef'=selected_collection.run_ref::text
     AND (
       (b.task_key='content_understanding' AND item.input_ref->>'kind'='content_understanding'
        AND EXISTS(SELECT 1 FROM linggan_content_understanding_request request
                   WHERE request.item_ref=item.item_ref AND request.batch_ref=b.batch_ref
                     AND request.request_ref::text=item.input_ref->>'requestRef'
                     AND request.domain_ref=selected_collection.domain_ref
                     AND request.work_ref=ANY(selected_collection.work_refs)))
     )
 )
