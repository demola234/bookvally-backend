#!/bin/sh
# Creates the local dev bucket in the docker-compose `storage` service (rustfs)
# and lets anyone read `uploads/` (avatars and other images the app shows by
# URL). Book files under `books/` stay private: clients get presigned URLs.
# Safe to re-run.
set -eu

S3="http://storage:9000"
SIGN="aws:amz:us-east-1:s3"
AUTH="$STORAGE_ACCESS_KEY:$STORAGE_SECRET_KEY"

until curl -sf -o /dev/null "$S3/health" || curl -s -o /dev/null "$S3/"; do
  echo "waiting for storage..."; sleep 1
done

status=$(curl -s -o /dev/null -w '%{http_code}' -X PUT --aws-sigv4 "$SIGN" --user "$AUTH" "$S3/$BUCKET")
case "$status" in
  200) echo "created bucket $BUCKET" ;;
  409) echo "bucket $BUCKET already exists" ;;
  *) echo "creating bucket $BUCKET failed: HTTP $status" >&2; exit 1 ;;
esac

cat > /tmp/policy.json <<POLICY
{
  "Version": "2012-10-17",
  "Statement": [{
    "Effect": "Allow",
    "Principal": {"AWS": ["*"]},
    "Action": ["s3:GetObject"],
    "Resource": ["arn:aws:s3:::$BUCKET/uploads/*"]
  }]
}
POLICY
curl -sf -X PUT --aws-sigv4 "$SIGN" --user "$AUTH" \
  -H 'Content-Type: application/json' --data-binary @/tmp/policy.json \
  "$S3/$BUCKET?policy" >/dev/null
echo "uploads/ is publicly readable"
