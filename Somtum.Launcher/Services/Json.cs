using System.IO;
using System.Runtime.Serialization.Json;
using System.Text;

namespace Somtum.Launcher.Services
{
    /// <summary>DataContract JSON (in .NET Framework itself: no extra packages).</summary>
    internal static class Json
    {
        public static T Read<T>(Stream stream) where T : class
        {
            var serializer = new DataContractJsonSerializer(typeof(T), new DataContractJsonSerializerSettings { UseSimpleDictionaryFormat = true });
            return serializer.ReadObject(stream) as T;
        }

        public static T Read<T>(string text) where T : class
        {
            using (var stream = new MemoryStream(Encoding.UTF8.GetBytes(text)))
                return Read<T>(stream);
        }

        public static string Write<T>(T value)
        {
            var serializer = new DataContractJsonSerializer(typeof(T), new DataContractJsonSerializerSettings { UseSimpleDictionaryFormat = true });
            using (var stream = new MemoryStream())
            {
                serializer.WriteObject(stream, value);
                return Encoding.UTF8.GetString(stream.ToArray());
            }
        }
    }
}
