# Build-time launcher for archmonitor_check(). Resolves the native binary and
# execs `archmonitor check`. Analysis stays in the CLI.

if(NOT DEFINED ARCHMONITOR_FORMAT OR ARCHMONITOR_FORMAT STREQUAL "")
  set(ARCHMONITOR_FORMAT text)
endif()

set(_am_bin "")
if(DEFINED ARCHMONITOR_BINARY AND NOT ARCHMONITOR_BINARY STREQUAL "")
  set(_am_bin "${ARCHMONITOR_BINARY}")
elseif(DEFINED ENV{ARCHMONITOR_BIN} AND NOT "$ENV{ARCHMONITOR_BIN}" STREQUAL "")
  set(_am_bin "$ENV{ARCHMONITOR_BIN}")
else()
  find_program(_am_found archmonitor)
  if(_am_found)
    set(_am_bin "${_am_found}")
  elseif(DEFINED ARCHMONITOR_SOURCE_DIR AND EXISTS "${ARCHMONITOR_SOURCE_DIR}/target/release/archmonitor")
    set(_am_bin "${ARCHMONITOR_SOURCE_DIR}/target/release/archmonitor")
  elseif(DEFINED ARCHMONITOR_SOURCE_DIR AND EXISTS "${ARCHMONITOR_SOURCE_DIR}/target/debug/archmonitor")
    set(_am_bin "${ARCHMONITOR_SOURCE_DIR}/target/debug/archmonitor")
  elseif(DEFINED ENV{CARGO_TARGET_DIR} AND EXISTS "$ENV{CARGO_TARGET_DIR}/release/archmonitor")
    set(_am_bin "$ENV{CARGO_TARGET_DIR}/release/archmonitor")
  elseif(DEFINED ENV{CARGO_TARGET_DIR} AND EXISTS "$ENV{CARGO_TARGET_DIR}/debug/archmonitor")
    set(_am_bin "$ENV{CARGO_TARGET_DIR}/debug/archmonitor")
  endif()
endif()

if(_am_bin STREQUAL "")
  message(FATAL_ERROR "archmonitor binary not found. Put archmonitor on PATH or set ARCHMONITOR_BIN.")
endif()

set(_am_cmd "${_am_bin}" check --format "${ARCHMONITOR_FORMAT}")
if(DEFINED ARCHMONITOR_CONFIG AND NOT ARCHMONITOR_CONFIG STREQUAL "")
  list(APPEND _am_cmd --config "${ARCHMONITOR_CONFIG}")
endif()

execute_process(
  COMMAND ${_am_cmd}
  RESULT_VARIABLE _am_rc
)
if(NOT _am_rc EQUAL 0)
  message(FATAL_ERROR "archmonitor check failed with exit code ${_am_rc}")
endif()
