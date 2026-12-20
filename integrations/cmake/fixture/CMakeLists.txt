cmake_minimum_required(VERSION 3.16)
project(archmonitor_cmake_fixture C)

list(APPEND CMAKE_MODULE_PATH "${CMAKE_CURRENT_LIST_DIR}/..")
include(ArchMonitor)

archmonitor_check(
  CONFIG "${CMAKE_CURRENT_LIST_DIR}/archmonitor.yaml"
  WORKING_DIRECTORY "${CMAKE_CURRENT_LIST_DIR}"
)
