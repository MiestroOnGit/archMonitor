# Thin CMake adapter: add a custom target that runs `archmonitor check`.
# Analysis stays in the native CLI. The binary is resolved when the target runs.

include_guard(GLOBAL)

set(ARCHMONITOR_CMAKE_DIR "${CMAKE_CURRENT_LIST_DIR}")

function(archmonitor_check)
  set(options ALL)
  set(oneValueArgs TARGET BINARY CONFIG FORMAT WORKING_DIRECTORY)
  cmake_parse_arguments(AM "${options}" "${oneValueArgs}" "" ${ARGN})

  if(NOT AM_TARGET)
    set(AM_TARGET archmonitor_check)
  endif()
  if(NOT AM_FORMAT)
    set(AM_FORMAT text)
  endif()
  if(NOT AM_WORKING_DIRECTORY)
    set(AM_WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}")
  endif()

  set(_am_runner "${ARCHMONITOR_CMAKE_DIR}/archmonitor_run.cmake")
  set(_am_cmd
    "${CMAKE_COMMAND}"
    "-DARCHMONITOR_BINARY=${AM_BINARY}"
    "-DARCHMONITOR_CONFIG=${AM_CONFIG}"
    "-DARCHMONITOR_FORMAT=${AM_FORMAT}"
    "-DARCHMONITOR_SOURCE_DIR=${CMAKE_SOURCE_DIR}"
    -P "${_am_runner}"
  )

  if(AM_ALL)
    add_custom_target(${AM_TARGET} ALL
      COMMAND ${_am_cmd}
      WORKING_DIRECTORY "${AM_WORKING_DIRECTORY}"
      USES_TERMINAL
      COMMENT "Running archmonitor check"
      VERBATIM
    )
  else()
    add_custom_target(${AM_TARGET}
      COMMAND ${_am_cmd}
      WORKING_DIRECTORY "${AM_WORKING_DIRECTORY}"
      USES_TERMINAL
      COMMENT "Running archmonitor check"
      VERBATIM
    )
  endif()
endfunction()
