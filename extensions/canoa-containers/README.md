# canoa-containers

Containers for Canoa's portal. It offers two providers of the `instance_controller` kind: `docker`, which runs each person's host in a
container of a Docker or Podman engine, and `kubernetes`, which runs it in a pod of a cluster (the pod's home in a claim, the link's
key in a secret), each made and ended through its HTTP API, and the small client of that API they are made on.

A build that does not carry it can run a person's host only as their own account. Not published; `canoa-host` carries it. Every
export is listed in [`AGENTS.md`](AGENTS.md).

## Development

```sh
cargo test -p canoa-containers --all-features
```

The tests run against a stand-in engine and a stand-in cluster API on loopback (the latter also over TLS, with certificates made as it
starts); no engine or cluster is needed. Tests that need a real Docker or Podman engine or a real cluster are ignored without
`CANOA_TEST_CONTAINER_ADDRESS` and `CANOA_TEST_CONTAINER_IMAGE`, or `CANOA_TEST_KUBECONFIG`, `CANOA_TEST_KUBE_NAMESPACE` and
`CANOA_TEST_KUBE_IMAGE`.

## License

MPL-2.0; see [LICENSE](../../LICENSE).
