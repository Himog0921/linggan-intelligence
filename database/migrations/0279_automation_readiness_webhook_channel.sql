-- Allow remote webhook notifications alongside local macOS desktop notifications.
-- Each channel tracks at-least-once delivery per alert episode independently.
ALTER TABLE linggan_automation_readiness_notification
 DROP CONSTRAINT IF EXISTS linggan_automation_readiness_notification_channel_check;

ALTER TABLE linggan_automation_readiness_notification
 ADD CONSTRAINT linggan_automation_readiness_notification_channel_allowed
 CHECK (channel IN ('macos_user_notification', 'feishu_webhook'));

DROP INDEX IF EXISTS linggan_automation_readiness_notification_sent;

CREATE UNIQUE INDEX linggan_automation_readiness_notification_sent
 ON linggan_automation_readiness_notification(transition_ref, channel)
 WHERE outcome = 'sent';
