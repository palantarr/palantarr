# Which build of an image the cluster has, and each deployment runs: sourced by
# palantarr.sh. An image keeps its tag, and its id here isn't the cluster's id
# for it, so what was loaded is noted on the node, by the id here, and what a
# deployment was rolled onto on the deployment. A build that was cut off before
# it was loaded, or loaded for another namespace, is then still told as new.

# Where the node keeps them: a file per image, holding its id.
LOADED_IDS=/var/lib/palantarr-images
# The annotation of a deployment with the image it was last rolled onto.
IMAGE_NOTE=palantarr.dev/image

image_id() { docker image inspect -f '{{.Id}}' "$1" 2>/dev/null || true; }

# What the node says was loaded, `<image>:<tag>:<id>` a line; nothing if none.
loaded_ids() {
  minikube -p "$PROFILE" ssh -- "cd $LOADED_IDS 2>/dev/null && grep -H . * || true" </dev/null 2>/dev/null | tr -d '\r'
}
note_loaded() {
  minikube -p "$PROFILE" ssh -- "sudo mkdir -p $LOADED_IDS && echo '$2' | sudo tee '$LOADED_IDS/$1' >/dev/null" </dev/null
}

# Whether the cluster lacks this build of `<image>:<tag>` ($1): its images
# ($2, `minikube image ls`) don't have it, or it was last given another ($3,
# `loaded_ids`).
unloaded() {
  local id; id="$(image_id "$1")"
  ! grep -q "/${1//./\\.}\$" <<<"$2" || ! grep -qxF "$1:$id" <<<"$3"
}

# Every deployment's note, `<deployment> <id>` a line.
rolled_ids() {
  k get deploy -o "jsonpath={range .items[*]}{.metadata.name}{' '}{.metadata.annotations.${IMAGE_NOTE//./\\.}}{'\\n'}{end}" 2>/dev/null | tr -d '\r'
}
# Whether deployment $1 runs another build than $2, by its note among $3. One
# with no note is new, or from before there were any: not said to.
runs_another() {
  local was; was="$(awk -v d="$1" '$1 == d { print $2 }' <<<"$3")"
  [ -n "$was" ] && [ "$was" != "$2" ]
}
note_rolled() { k annotate "deploy/$1" "$IMAGE_NOTE=$2" --overwrite >/dev/null; }
