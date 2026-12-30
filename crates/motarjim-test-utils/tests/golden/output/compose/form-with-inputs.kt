import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.text.font.FontWeight

@Composable
fun GeneratedPage() {
    Column(modifier = Modifier.fillMaxSize()) {
        Box() {
            Column(modifier = Modifier.padding(16.dp)) {
                OutlinedTextField(
                    value = "",
                    onValueChange = { },
                    label = { Text("Input") }
                )
                Button(onClick = { }) {
                    Text("Submit")
                }
            }
            Spacer(modifier = Modifier.height(8.dp))
        }
    }
}
