# fishers-int-club-stripe — the fishers API on the int ring (namespace fishers-int).
# Per-club Stripe keys at KV_MOUNT/fishers/int/clubs/<club_id>/stripe (KV v2).
# KV_MOUNT is substituted by apply.sh. No list anywhere: the API always knows
# the club id it wants, and nothing should be able to enumerate clubs' keys.

# Write a key (new version) and read it back.
path "KV_MOUNT/data/fishers/int/clubs/+/stripe" {
  capabilities = ["create", "read", "update"]
}

# Remove a club's key: delete every version and the metadata.
path "KV_MOUNT/metadata/fishers/int/clubs/+/stripe" {
  capabilities = ["delete"]
}

# Replace a key: destroy the old versions permanently.
path "KV_MOUNT/destroy/fishers/int/clubs/+/stripe" {
  capabilities = ["update"]
}
