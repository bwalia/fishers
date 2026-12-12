# gullycricket-prod-club-stripe — the gullycricket API on the prod ring (namespace gullycricket-prod).
# Per-club Stripe keys at KV_MOUNT/gullycricket/prod/clubs/<club_id>/stripe (KV v2).
# KV_MOUNT is substituted by apply.sh. No list anywhere: the API always knows
# the club id it wants, and nothing should be able to enumerate clubs' keys.

# Write a key (new version) and read it back.
path "KV_MOUNT/data/gullycricket/prod/clubs/+/stripe" {
  capabilities = ["create", "read", "update"]
}

# Remove a club's key: delete every version and the metadata.
path "KV_MOUNT/metadata/gullycricket/prod/clubs/+/stripe" {
  capabilities = ["delete"]
}

# Replace a key: destroy the old versions permanently.
path "KV_MOUNT/destroy/gullycricket/prod/clubs/+/stripe" {
  capabilities = ["update"]
}
