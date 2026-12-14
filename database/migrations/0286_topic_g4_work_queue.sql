-- A domain-level request coalesces bursts of assignment and catalog changes.
-- A worker acknowledges only the generation it observed before processing.
CREATE TABLE linggan_topic_g4_work_queue (
 domain_ref uuid PRIMARY KEY REFERENCES observation_domain,
 generation bigint NOT NULL CHECK (generation > 0),
 handled_generation bigint NOT NULL DEFAULT 0 CHECK (handled_generation >= 0),
 CHECK (handled_generation <= generation)
);

CREATE FUNCTION linggan_topic_g4_enqueue(target_domain uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
 IF target_domain IS NULL THEN RETURN; END IF;
 INSERT INTO linggan_topic_g4_work_queue AS work (domain_ref,generation)
 VALUES (target_domain,1)
 ON CONFLICT (domain_ref) DO UPDATE SET generation=work.generation+1;
 PERFORM pg_notify('linggan_topic_g4_work',target_domain::text);
END;
$$;

CREATE FUNCTION linggan_topic_g4_enqueue_assignment() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 PERFORM linggan_topic_g4_enqueue(u.domain_ref)
 FROM linggan_topic_assignment_unit_window w
 JOIN linggan_topic_assignment_unit u USING (unit_ref)
 WHERE w.window_ref=NEW.window_ref AND u.source_kind IN ('author','comment');
 RETURN NULL;
END;
$$;

CREATE TRIGGER linggan_topic_g4_assignment_ready
 AFTER INSERT ON linggan_topic_research_result
 FOR EACH ROW EXECUTE FUNCTION linggan_topic_g4_enqueue_assignment();

CREATE FUNCTION linggan_topic_g4_enqueue_definition() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 PERFORM linggan_topic_g4_enqueue(b.domain_ref)
 FROM linggan_topic_map_binding b
 WHERE b.topic_ref=NEW.topic_ref
 ORDER BY b.version DESC LIMIT 1;
 RETURN NULL;
END;
$$;

CREATE TRIGGER linggan_topic_g4_definition_changed
 AFTER INSERT ON linggan_topic_definition
 FOR EACH ROW EXECUTE FUNCTION linggan_topic_g4_enqueue_definition();

CREATE FUNCTION linggan_topic_g4_enqueue_binding() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 PERFORM linggan_topic_g4_enqueue(NEW.domain_ref);
 RETURN NULL;
END;
$$;

CREATE TRIGGER linggan_topic_g4_binding_changed
 AFTER INSERT ON linggan_topic_map_binding
 FOR EACH ROW EXECUTE FUNCTION linggan_topic_g4_enqueue_binding();
