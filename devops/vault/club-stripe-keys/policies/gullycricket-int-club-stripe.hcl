# gullycricket-int-club-stripe — the gullycricket API on the int ring (namespace gullycricket-int).
# Per-club Stripe keys at KV_MOUNT/gullycricket/int/clubs/<club_id>/stripe (KV v2).
# KV_MOUNT is substituted by apply.sh. No list anywhere: the API always knows
# the club id it wants, and nothing should be able to enumerate clubs' keys.

# Write a key (new version) and read it back.
path "KV_MOUNT/data/gullycricket/int/clubs/+/stripe" {
  capabilities = ["create", "read", "update"]
}

# Remove a club's key: delete every version and the metadata.
path "KV_MOUNT/metadata/gullycricket/int/clubs/+/stripe" {
  capabilities = ["delete"]
}

# Replace a key: destroy the old versions permanently.
path "KV_MOUNT/destroy/gullycricket/int/clubs/+/stripe" {
  capabilities = ["update"]
}
