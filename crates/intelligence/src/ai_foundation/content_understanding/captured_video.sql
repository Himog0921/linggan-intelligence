raw.payload->>'type' = 'video'
            OR (jsonb_typeof(raw.payload->'video') = 'string' AND btrim(raw.payload->>'video') <> '')
            OR (jsonb_typeof(raw.payload->'videoDownloadUrl') = 'string' AND btrim(raw.payload->>'videoDownloadUrl') <> '')
            OR (jsonb_typeof(raw.payload->'videoPlayUrl') = 'string' AND btrim(raw.payload->>'videoPlayUrl') <> '')
            OR EXISTS (SELECT 1 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(raw.payload->'videoStreams')='array' THEN raw.payload->'videoStreams' ELSE '[]'::jsonb END) stream WHERE jsonb_typeof(stream->'url')='string' AND btrim(stream->>'url') <> '')
