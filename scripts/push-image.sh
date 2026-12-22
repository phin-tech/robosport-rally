#!/bin/sh
# Builds the last commit for the homelab cluster and pushes it to ECR, tagged by commit.
# To release it, put the printed name in the homelab repo's k8s/apps/rally/values.yaml.
# Needs Docker and an AWS login (`aws login`).
set -eu
cd "$(dirname "$0")/.."
region=us-east-2
commit=$(git rev-parse HEAD)
registry=$(aws sts get-caller-identity --query Account --output text).dkr.ecr.$region.amazonaws.com
image=$registry/robosport-rally:$commit

aws ecr get-login-password --region $region | docker login --username AWS --password-stdin "$registry"
# From the commit itself, so uncommitted changes can't slip in under its name.
source=$(mktemp -d)
trap 'rm -rf "$source"' EXIT
git archive "$commit" | tar -x -C "$source"
docker buildx build --platform linux/amd64 --provenance=false --tag "$image" --push "$source"
echo "$image"
