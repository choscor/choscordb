set(CHOSCORDB_RUST_TOOLCHAIN_FILE "${CMAKE_CURRENT_LIST_DIR}/../rust-toolchain.toml")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${CHOSCORDB_RUST_TOOLCHAIN_FILE}")
file(STRINGS "${CHOSCORDB_RUST_TOOLCHAIN_FILE}" CHOSCORDB_RUST_VERSION REGEX "^channel = \"[0-9]+\\.[0-9]+\\.[0-9]+\"$")
string(REGEX REPLACE "^channel = \"(.*)\"$" "\\1" CHOSCORDB_RUST_VERSION "${CHOSCORDB_RUST_VERSION}")
if(NOT CHOSCORDB_RUST_VERSION)
  message(FATAL_ERROR "rust-toolchain.toml must pin an exact Rust version")
endif()

function(choscordb_require_pinned_rust rustc)
  get_filename_component(source_directory "${CHOSCORDB_RUST_TOOLCHAIN_FILE}" DIRECTORY)
  execute_process(COMMAND "${rustc}" --version
    WORKING_DIRECTORY "${source_directory}"
    OUTPUT_VARIABLE version ERROR_VARIABLE details RESULT_VARIABLE result
    OUTPUT_STRIP_TRAILING_WHITESPACE)
  if(NOT result EQUAL 0 OR NOT version MATCHES "^rustc ([^ ]+)" OR NOT CMAKE_MATCH_1 STREQUAL CHOSCORDB_RUST_VERSION)
    message(FATAL_ERROR
      "The build needs Rust ${CHOSCORDB_RUST_VERSION}, but ${rustc} gave: ${version}\n${details}\n"
      "Run `rustup toolchain install ${CHOSCORDB_RUST_VERSION}`, then configure again with `cmake --fresh`.")
  endif()
endfunction()

function(choscordb_prepare_pinned_rust)
  find_program(rustc rustc HINTS "$ENV{CARGO_HOME}/bin" "$ENV{HOME}/.cargo/bin" "$ENV{USERPROFILE}/.cargo/bin" NO_CACHE REQUIRED)
  choscordb_require_pinned_rust("${rustc}")
endfunction()
