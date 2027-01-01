# Notifications

Manage your personal notification preferences under **Your settings → Notifications**:

- **Delivery mode**: choose **Instant alerts** or **Periodic digest** (batched
  into one message).
- **Event categories**: pick which categories notify you (`requests`, `media`,
  `downloads`, `jobs`, `follows`).
- **Quiet hours (UTC)**: set a start and end time in `HH:MM` (for example
  `22:00` to `07:00`). Alerts triggered during quiet hours are queued and
  delivered as a digest once quiet hours end.
- **Personal webhook URL**: optionally receive your own instant alerts and
  digests at a personal JSON webhook endpoint. It must be on the public
  internet: not this machine or a private network, redirects included.
