#!/usr/bin/env bash
set -euo pipefail

REGION="${AWS_REGION:-ap-northeast-2}"
TABLE="${DYNAMO_TABLE:-raw_messages}"

aws dynamodb create-table \
  --region "$REGION" \
  --table-name "$TABLE" \
  --attribute-definitions \
      AttributeName=room_id,AttributeType=S \
      AttributeName=ts_seq,AttributeType=S \
      AttributeName=team_id,AttributeType=N \
  --key-schema AttributeName=room_id,KeyType=HASH AttributeName=ts_seq,KeyType=RANGE \
  --billing-mode PAY_PER_REQUEST \
  --global-secondary-indexes '[{"IndexName":"GSI1","KeySchema":[{"AttributeName":"team_id","KeyType":"HASH"},{"AttributeName":"ts_seq","KeyType":"RANGE"}],"Projection":{"ProjectionType":"ALL"}}]'

aws dynamodb wait table-exists --region "$REGION" --table-name "$TABLE"

aws dynamodb update-time-to-live \
  --region "$REGION" \
  --table-name "$TABLE" \
  --time-to-live-specification "Enabled=true, AttributeName=ttl"

echo "DynamoDB table '$TABLE' in $REGION is ACTIVE with TTL enabled."
