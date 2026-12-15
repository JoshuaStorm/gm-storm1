# Anneal MIR checks

The four requests cover selected functions in standalone Rust units on native x86-64 Linux. The v1 specifications check safety with a body-count property. The pointer specification includes a caller memory precondition. These checks leave ARM code generation, the callers and end-to-end output correctness outside their scope.

The workflow runs cargo-anneal 0.2.0-alpha.18 and uploads the receipts plus an input manifest. On macOS the native verifier cannot run under Rosetta's executable mapping. Inspect downloaded receipts locally with the same CLI version.

```sh
gh run download RUN_ID -n anneal-receipts-v3 -D build/receipts/RUN_ID
python3 tools/verification.py build/receipts/RUN_ID
```

The validator runs the Anneal schema and policy checks with three explicit alpha feature allowances, rejects taint and missing replays, and compares scope, selected functions, Rust sources and Lean proof inputs. The two hashes in each requests.json entry identify the request file bytes and the verifier's normalized request. When changing a request, generate a fresh Linux receipt, review its configuration and selection, and update those two hashes together. File paths are relative to each request.

The independent Lean build checks public theorem dependencies with `python3 tools/verification.py --lean lake`. The trusted base includes the native bv_decide checker. The assembly inventory in ../assembly.json records each parsed macro's token digest. Review the affected instructions and verification category before updating a digest. Macro expansion is outside this source inventory.
