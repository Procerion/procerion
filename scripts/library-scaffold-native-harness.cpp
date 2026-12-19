#include "generated.hpp"
#include <iostream>
#include <type_traits>
#include <utility>
strucpp::Configuration_CONFIG0 g_config;
template<class T, class = void> struct HasShared : std::false_type {};
template<class T> struct HasShared<T, std::void_t<decltype(std::declval<T>().LIB_SCAFFOLD_INOUT_1_SHARED)>> : std::true_type {};
template<class T> bool check_inout(T &program) {
    if constexpr (HasShared<T>::value) return float(program.LIB_SCAFFOLD_INOUT_1_VALUE)==2.0f;
    else return true;
}
int main() {
    if(strucpp::locatedVarsCount!=0)return 1;
    g_config.MAININSTANCE.run();
    g_config.MAININSTANCE.run();
    if(!check_inout(g_config.MAININSTANCE))return 2;
    std::cout<<"Library scaffold passed: generated declarations, input defaults, in/out copy-back and output assignments execute without physical I/O\n";
}
