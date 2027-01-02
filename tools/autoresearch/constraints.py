"""Repository-wide constraints shared by autoresearch prompts and harvested PRs."""

CORE_FIRMWARE_RULE = (
    "Core firmware constraint: substantial Python logic is forbidden in core firmware. "
    "Core firmware logic must remain in Rust. Python is allowed only for thin tooling "
    "around firmware, such as packaging, research, and thin wrappers."
)
